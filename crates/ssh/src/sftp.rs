//! SFTP subsystem on an existing russh connection plus file transfers.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use russh::client::Handle;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::OpenFlags;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::client::PromptHandler;
use crate::{RemoteEntry, SshEvent, WakeFn, remote_join};

type EventTx = tokio::sync::mpsc::UnboundedSender<SshEvent>;

const CHUNK: usize = 256 * 1024;

pub async fn ensure(
    slot: &mut Option<Arc<SftpSession>>,
    session: &Handle<PromptHandler>,
) -> Result<Arc<SftpSession>, String> {
    if let Some(s) = slot.as_ref() {
        return Ok(s.clone());
    }
    let channel = session
        .channel_open_session()
        .await
        .map_err(|e| format!("open sftp channel: {e}"))?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|e| format!("sftp subsystem refused: {e}"))?;
    let sftp = SftpSession::new(channel.into_stream())
        .await
        .map_err(|e| format!("sftp init: {e}"))?;
    let arc = Arc::new(sftp);
    *slot = Some(arc.clone());
    Ok(arc)
}

pub async fn list(sftp: &SftpSession, path: &str) -> Result<Vec<RemoteEntry>, String> {
    let mut out = Vec::new();
    let read_dir = sftp
        .read_dir(path)
        .await
        .map_err(|e| format!("list {path}: {e}"))?;
    for entry in read_dir {
        let name = entry.file_name().to_string();
        let metadata = entry.metadata();
        out.push(RemoteEntry {
            path: remote_join(path, &name),
            name,
            is_dir: metadata.is_dir(),
            is_symlink: metadata.is_symlink(),
            size: metadata.size.unwrap_or(0),
            mtime: metadata.mtime.unwrap_or(0),
            permissions: metadata.permissions.unwrap_or(0),
        });
    }
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

fn progress(ev: &EventTx, wake: &Option<WakeFn>, id: u64, done: u64, total: u64) {
    let _ = ev.send(SshEvent::TransferProgress { id, done, total });
    if let Some(w) = wake {
        w();
    }
}

fn finish(ev: &EventTx, wake: &Option<WakeFn>, id: u64, ok: bool, message: String) {
    let _ = ev.send(SshEvent::TransferDone { id, ok, message });
    if let Some(w) = wake {
        w();
    }
}

pub async fn download(
    sftp: &SftpSession,
    remote: &str,
    local: &Path,
    id: u64,
    cancel: Arc<AtomicBool>,
    ev: &EventTx,
    wake: &Option<WakeFn>,
) {
    let result: Result<u64, String> = async {
        let mut src = sftp
            .open(remote)
            .await
            .map_err(|e| format!("open {remote}: {e}"))?;
        let total = src
            .metadata()
            .await
            .map(|m| m.size)
            .ok()
            .flatten()
            .unwrap_or(0);
        let mut dst = tokio::fs::File::create(local)
            .await
            .map_err(|e| format!("create {}: {e}", local.display()))?;
        let mut done: u64 = 0;
        let mut buf = vec![0u8; CHUNK];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let n = src
                .read(&mut buf)
                .await
                .map_err(|e| format!("read {remote}: {e}"))?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n])
                .await
                .map_err(|e| format!("write {}: {e}", local.display()))?;
            done += n as u64;
            progress(ev, wake, id, done, total);
        }
        dst.flush().await.map_err(|e| e.to_string())?;
        Ok(done.max(total))
    }
    .await;
    match result {
        Ok(_) => finish(ev, wake, id, true, format!("Downloaded {remote}")),
        Err(m) => finish(ev, wake, id, false, m),
    }
}

pub async fn upload(
    sftp: &SftpSession,
    local: &Path,
    remote: &str,
    id: u64,
    cancel: Arc<AtomicBool>,
    ev: &EventTx,
    wake: &Option<WakeFn>,
) {
    let result: Result<(), String> = async {
        let mut src = tokio::fs::File::open(local)
            .await
            .map_err(|e| format!("open {}: {e}", local.display()))?;
        let total = src.metadata().await.map(|m| m.len()).unwrap_or(0);
        let mut dst = sftp
            .open_with_flags(
                remote,
                OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE,
            )
            .await
            .map_err(|e| format!("create {remote}: {e}"))?;
        let mut done: u64 = 0;
        let mut buf = vec![0u8; CHUNK];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let n = src
                .read(&mut buf)
                .await
                .map_err(|e| format!("read {}: {e}", local.display()))?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n])
                .await
                .map_err(|e| format!("write {remote}: {e}"))?;
            done += n as u64;
            progress(ev, wake, id, done, total);
        }
        let _ = dst.flush().await;
        // Best-effort executable-bit preservation for unix-like remotes.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(local) {
                let mode = meta.permissions().mode();
                if mode & 0o111 != 0 {
                    let attrs = russh_sftp::protocol::FileAttributes {
                        permissions: Some(mode & 0o777),
                        ..Default::default()
                    };
                    let _ = sftp.set_metadata(remote, attrs).await;
                }
            }
        }
        Ok(())
    }
    .await;
    match result {
        Ok(()) => finish(ev, wake, id, true, format!("Uploaded {}", local.display())),
        Err(m) => finish(ev, wake, id, false, m),
    }
}
