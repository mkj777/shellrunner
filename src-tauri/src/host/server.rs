use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;

use super::Msg;
use crate::proto::{read_frame, write_frame, Frame};

pub fn next_client() -> u64 {
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}

fn serve_client<S>(stream: S, tx: Sender<Msg>, pid: Option<u32>)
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
            pid,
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

pub fn bind(endpoint: &str) -> Result<crate::ipc::Listener, String> {
    crate::ipc::bind(endpoint)
}

pub async fn serve(listener: crate::ipc::Listener, tx: Sender<Msg>) {
    crate::ipc::serve(listener, move |stream, pid| {
        serve_client(stream, tx.clone(), pid)
    })
    .await
}
