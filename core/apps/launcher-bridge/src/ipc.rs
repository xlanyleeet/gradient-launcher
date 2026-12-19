#[cfg(windows)]
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

#[derive(Clone)]
pub(super) struct IpcEndpoint {
    #[cfg(windows)]
    pipe_name: String,
    #[cfg(unix)]
    socket_path: PathBuf,
}

#[cfg(windows)]
pub(super) type IpcStream = tokio::net::windows::named_pipe::NamedPipeServer;

#[cfg(unix)]
pub(super) type IpcStream = tokio::net::UnixStream;

impl IpcEndpoint {
    pub(super) fn for_directory(directory: &Path) -> Self {
        #[cfg(windows)]
        {
            let canonical = std::fs::canonicalize(directory)
                .unwrap_or_else(|_| directory.to_path_buf());
            let digest = Sha256::digest(canonical.to_string_lossy().as_bytes());
            let mut hex = String::with_capacity(16);
            for byte in &digest[..8] {
                hex.push_str(&format!("{byte:02x}"));
            }
            Self {
                pipe_name: format!(r"\\.\pipe\gradient-native-core-{hex}"),
            }
        }
        #[cfg(unix)]
        {
            Self {
                socket_path: directory.join("gradient-native.sock"),
            }
        }
    }

    pub(super) fn cleanup(&self) {
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&self.socket_path);
        }
    }
}

async fn bridge_stdio<S>(stream: S) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut stream_rx, mut stream_tx) = tokio::io::split(stream);
    let mut stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();

    let to_core = async {
        let res = tokio::io::copy(&mut stdin, &mut stream_tx).await;
        let _ = stream_tx.shutdown().await;
        res
    };
    let from_core = async {
        let res = tokio::io::copy(&mut stream_rx, &mut stdout).await;
        let _ = stdout.flush().await;
        res
    };

    tokio::select! {
        res = to_core => { res?; }
        res = from_core => { res?; }
    }
    Ok(())
}

pub(super) async fn try_proxy_to_running(
    endpoint: &IpcEndpoint,
) -> std::result::Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        const ERROR_PIPE_BUSY: i32 = 231;
        for attempt in 0..5 {
            match ClientOptions::new().open(&endpoint.pipe_name) {
                Ok(client) => {
                    bridge_stdio(client).await?;
                    return Ok(true);
                }
                Err(err)
                    if attempt < 4
                        && (err.raw_os_error() == Some(ERROR_PIPE_BUSY)
                            || matches!(
                                err.kind(),
                                io::ErrorKind::NotFound
                                    | io::ErrorKind::WouldBlock
                                    | io::ErrorKind::ConnectionRefused
                            )) =>
                {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                Err(_) => return Ok(false),
            }
        }
        Ok(false)
    }

    #[cfg(unix)]
    {
        for attempt in 0..5 {
            match tokio::net::UnixStream::connect(&endpoint.socket_path).await {
                Ok(stream) => {
                    bridge_stdio(stream).await?;
                    return Ok(true);
                }
                Err(err)
                    if attempt < 4
                        && matches!(
                            err.kind(),
                            io::ErrorKind::NotFound
                                | io::ErrorKind::ConnectionRefused
                                | io::ErrorKind::WouldBlock
                        ) =>
                {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                Err(_) => return Ok(false),
            }
        }
        Ok(false)
    }
}

pub(super) fn spawn_ipc_server<F>(
    endpoint: IpcEndpoint,
    shutting_down: Arc<AtomicBool>,
    on_client: F,
) -> io::Result<()>
where
    F: Fn(IpcStream) + Send + Sync + 'static,
{
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ServerOptions;
        let mut server = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&endpoint.pipe_name)?;
        tokio::spawn(async move {
            loop {
                if server.connect().await.is_err() {
                    break;
                }
                let connected = server;
                match ServerOptions::new()
                    .reject_remote_clients(true)
                    .create(&endpoint.pipe_name)
                {
                    Ok(next) => server = next,
                    Err(_) => {
                        if !shutting_down.load(Ordering::Acquire) {
                            on_client(connected);
                        }
                        break;
                    }
                }
                // Під час підготовки оновлення нові клієнти не приймаються, але сервер
                // лишається живим: якщо оновлення скасують, перепідключення знову працює.
                if shutting_down.load(Ordering::Acquire) {
                    drop(connected);
                    continue;
                }
                on_client(connected);
            }
        });
        Ok(())
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::remove_file(&endpoint.socket_path);
        let listener = tokio::net::UnixListener::bind(&endpoint.socket_path)?;
        let _ = std::fs::set_permissions(
            &endpoint.socket_path,
            std::fs::Permissions::from_mode(0o600),
        );
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        // Під час підготовки оновлення відхиляємо клієнта, але не зупиняємо сервер.
                        if shutting_down.load(Ordering::Acquire) {
                            drop(stream);
                            continue;
                        }
                        on_client(stream);
                    }
                    Err(_) => break,
                }
            }
            endpoint.cleanup();
        });
        Ok(())
    }
}
