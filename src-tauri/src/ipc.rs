//! Where a local endpoint is listened on: a named pipe for this user on Windows, a Unix socket of mode 600 elsewhere.

#[cfg(windows)]
mod platform {
    use crate::proto::Stream;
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

    /// Fails if another process already serves this endpoint.
    pub fn bind(name: &str) -> Result<Listener, String> {
        Ok(Listener {
            name: name.to_string(),
            first: instance(name, true)?,
        })
    }

    /// The process at the other end of a connected pipe.
    fn client_pid(pipe: &NamedPipeServer) -> Option<u32> {
        use std::os::windows::io::AsRawHandle;
        let mut pid = 0;
        let ok = unsafe {
            windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId(
                pipe.as_raw_handle(),
                &mut pid,
            )
        };
        (ok != 0 && pid != 0).then_some(pid)
    }

    /// Opens a pipe and names the process that serves it. A pipe that stays busy is an error of its
    /// own (`super::is_busy`), as its process is there and does not let anybody in.
    pub async fn reach(name: &str) -> std::io::Result<(Box<dyn Stream>, Option<u32>)> {
        use std::os::windows::io::AsRawHandle;
        let mut tries = 0;
        let pipe = loop {
            match tokio::net::windows::named_pipe::ClientOptions::new().open(name) {
                Err(e) if super::is_busy(&e) && tries < 20 => {
                    tries += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                other => break other?,
            }
        };
        let mut pid = 0;
        let ok = unsafe {
            windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId(
                pipe.as_raw_handle(),
                &mut pid,
            )
        };
        Ok((Box::new(pipe), (ok != 0 && pid != 0).then_some(pid)))
    }

    pub async fn serve(
        listener: Listener,
        on: impl Fn(Box<dyn Stream>, Option<u32>) + Send + 'static,
    ) {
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
            let pid = client_pid(&server);
            on(Box::new(std::mem::replace(&mut server, next)), pid);
        }
    }
}

#[cfg(unix)]
mod platform {
    use crate::proto::Stream;
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::UnixListener;

    pub struct Listener(UnixListener);

    /// Fails if another process already serves this endpoint.
    pub fn bind(path: &str) -> Result<Listener, String> {
        if std::os::unix::net::UnixStream::connect(path).is_ok() {
            return Err("Another process already serves this folder".into());
        }
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(path).map_err(|e| e.to_string())?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
        Ok(Listener(listener))
    }

    /// Opens a socket and names the process that serves it.
    pub async fn reach(path: &str) -> std::io::Result<(Box<dyn Stream>, Option<u32>)> {
        let stream = tokio::net::UnixStream::connect(path).await?;
        let pid = stream.peer_cred().ok().and_then(|c| c.pid());
        let pid = pid.and_then(|p| u32::try_from(p).ok());
        Ok((Box::new(stream), pid))
    }

    pub async fn serve(
        listener: Listener,
        on: impl Fn(Box<dyn Stream>, Option<u32>) + Send + 'static,
    ) {
        loop {
            match listener.0.accept().await {
                Ok((stream, _)) => {
                    let pid = stream
                        .peer_cred()
                        .ok()
                        .and_then(|c| c.pid())
                        .and_then(|p| u32::try_from(p).ok());
                    on(Box::new(stream), pid)
                }
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
            }
        }
    }
}

pub use platform::{bind, reach, serve, Listener};

/// Whether a process serves the endpoint but takes no more connections.
pub fn is_busy(e: &std::io::Error) -> bool {
    cfg!(windows) && e.raw_os_error() == Some(231)
}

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
