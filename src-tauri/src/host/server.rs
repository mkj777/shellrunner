use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;

use super::Msg;
use crate::proto::{read_frame, write_frame, Frame};

pub fn next_client() -> u64 {
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}

fn serve_client<S>(stream: S, tx: Sender<Msg>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin + 'static,
{
    let client = next_client();
    let (mut read, mut write) = tokio::io::split(stream);
    let (out, mut queued) = tokio::sync::mpsc::unbounded_channel::<Frame>();
    if tx
        .send(Msg::Connect {
            client,
            out,
            remote: false,
        })
        .is_err()
    {
        return;
    }
    tokio::spawn(async move {
        while let Some(frame) = queued.recv().await {
            if write_frame(&mut write, &frame).await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        while let Ok(frame) = read_frame(&mut read).await {
            let Frame::Json(message) = frame else {
                continue;
            };
            if tx.send(Msg::Request { client, message }).is_err() {
                break;
            }
        }
        let _ = tx.send(Msg::Disconnect(client));
    });
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn user_sid() -> Option<String> {
        unsafe {
            let mut token = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            let mut buf = vec![0u64; 64];
            let mut len = 0;
            let ok = GetTokenInformation(
                token,
                TokenUser,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                &mut len,
            );
            CloseHandle(token);
            if ok == 0 {
                return None;
            }
            let user = &*buf.as_ptr().cast::<TOKEN_USER>();
            let mut text = std::ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
                return None;
            }
            let len = (0..).take_while(|&i| *text.add(i) != 0).count();
            let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
            LocalFree(text.cast());
            Some(sid)
        }
    }

    /// Full access for this user and nobody else.
    pub fn sddl(sid: &str) -> String {
        format!("D:P(A;;GA;;;{sid})")
    }

    pub struct Listener {
        name: String,
        first: NamedPipeServer,
    }

    fn instance(name: &str, first: bool) -> Result<NamedPipeServer, String> {
        let sid = user_sid().ok_or("Could not read the user's identity")?;
        let text = wide(&sddl(&sid));
        let mut descriptor: *mut c_void = std::ptr::null_mut();
        let converted = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if converted == 0 {
            return Err("Could not protect the pipe".into());
        }
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let pipe = unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(
                    name,
                    (&mut attributes as *mut SECURITY_ATTRIBUTES).cast(),
                )
        };
        unsafe { LocalFree(descriptor) };
        pipe.map_err(|e| format!("Could not listen on {name}: {e}"))
    }

    /// Fails if another host already serves this data folder.
    pub fn bind(name: &str) -> Result<Listener, String> {
        Ok(Listener {
            name: name.to_string(),
            first: instance(name, true)?,
        })
    }

    pub async fn serve(listener: Listener, tx: Sender<Msg>) {
        let mut server = listener.first;
        loop {
            if server.connect().await.is_err() {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            let next = loop {
                match instance(&listener.name, false) {
                    Ok(next) => break next,
                    Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
                }
            };
            serve_client(std::mem::replace(&mut server, next), tx.clone());
        }
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::UnixListener;

    pub struct Listener(UnixListener);

    /// Fails if another host already serves this data folder.
    pub fn bind(path: &str) -> Result<Listener, String> {
        if std::os::unix::net::UnixStream::connect(path).is_ok() {
            return Err("A session host is already running".into());
        }
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(path).map_err(|e| e.to_string())?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
        Ok(Listener(listener))
    }

    pub async fn serve(listener: Listener, tx: Sender<Msg>) {
        loop {
            match listener.0.accept().await {
                Ok((stream, _)) => serve_client(stream, tx.clone()),
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
            }
        }
    }
}

pub use platform::{bind, serve};

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn only_this_user_may_use_the_pipe() {
        assert_eq!(
            super::platform::sddl("S-1-5-21-1"),
            "D:P(A;;GA;;;S-1-5-21-1)"
        );
    }
}
