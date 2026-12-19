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

const TOKEN_FILE: &str = "gradient-native.ipc-token";
const MAX_TOKEN_LINE: usize = 128;

#[derive(Clone)]
pub(super) struct IpcEndpoint {
    /// Файл із випадковим токеном підключення. Лежить у каталозі даних користувача,
    /// тож інші користувачі ПК не можуть його прочитати й підключитися до ядра.
    token_path: std::path::PathBuf,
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
                token_path: directory.join(TOKEN_FILE),
                pipe_name: format!(r"\\.\pipe\gradient-native-core-{hex}"),
            }
        }
        #[cfg(unix)]
        {
            Self {
                token_path: directory.join(TOKEN_FILE),
                socket_path: directory.join("gradient-native.sock"),
            }
        }
    }

    pub(super) fn cleanup(&self) {
        let _ = std::fs::remove_file(&self.token_path);
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&self.socket_path);
        }
    }

    fn write_new_token(&self) -> io::Result<String> {
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&self.token_path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        std::io::Write::write_all(&mut file, token.as_bytes())?;
        file.sync_all()?;
        Ok(token)
    }

    fn read_token(&self) -> io::Result<String> {
        Ok(std::fs::read_to_string(&self.token_path)?.trim().to_owned())
    }
}

fn tokens_equal(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Перший рядок від клієнта має бути токеном; до перевірки ядро нічого не надсилає,
/// тому клієнт без токена не бачить навіть подій.
async fn authenticate<S: AsyncRead + Unpin>(stream: &mut S, expected: &str) -> bool {
    use tokio::io::AsyncReadExt;
    let read_line = async {
        let mut line = Vec::with_capacity(MAX_TOKEN_LINE);
        loop {
            let byte = stream.read_u8().await.ok()?;
            if byte == b'\n' {
                break;
            }
            if line.len() >= MAX_TOKEN_LINE {
                return None;
            }
            line.push(byte);
        }
        while line.last() == Some(&b'\r') {
            line.pop();
        }
        Some(line)
    };
    match tokio::time::timeout(Duration::from_secs(5), read_line).await {
        Ok(Some(line)) => tokens_equal(&line, expected.as_bytes()),
        _ => false,
    }
}

async fn bridge_stdio<S>(mut stream: S, token: &str) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    stream.write_all(format!("{token}\n").as_bytes()).await?;
    stream.flush().await?;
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
    let Ok(token) = endpoint.read_token() else {
        return Ok(false);
    };
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        const ERROR_PIPE_BUSY: i32 = 231;
        for attempt in 0..5 {
            match ClientOptions::new().open(&endpoint.pipe_name) {
                Ok(client) => {
                    bridge_stdio(client, &token).await?;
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
                    bridge_stdio(stream, &token).await?;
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
    let token = Arc::new(endpoint.write_new_token()?);
    let on_client = Arc::new(on_client);
    let accept = move |mut stream: IpcStream| {
        let token = token.clone();
        let on_client = on_client.clone();
        tokio::spawn(async move {
            if authenticate(&mut stream, &token).await {
                on_client(stream);
            }
        });
    };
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
                            accept(connected);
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
                accept(connected);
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
                        accept(stream);
                    }
                    Err(_) => break,
                }
            }
            endpoint.cleanup();
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn authenticate_accepts_only_the_exact_token() {
        let (mut client, mut server) = tokio::io::duplex(256);
        client.write_all(b"secret-token\r\n").await.unwrap();
        assert!(authenticate(&mut server, "secret-token").await);

        let (mut client, mut server) = tokio::io::duplex(256);
        client.write_all(b"secret-tokem\n").await.unwrap();
        assert!(!authenticate(&mut server, "secret-token").await);

        let (mut client, mut server) = tokio::io::duplex(1024);
        client.write_all(&[b'a'; 300]).await.unwrap();
        assert!(!authenticate(&mut server, "secret-token").await);

        let (client, mut server) = tokio::io::duplex(256);
        drop(client);
        assert!(!authenticate(&mut server, "secret-token").await);
    }

    #[test]
    fn tokens_compare_in_full() {
        assert!(tokens_equal(b"abc", b"abc"));
        assert!(!tokens_equal(b"abc", b"abd"));
        assert!(!tokens_equal(b"abc", b"abcd"));
    }
}
