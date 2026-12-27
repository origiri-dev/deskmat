//! Local Unix domain socket IPC protocol, server, and client for `deskmat`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tracing::warn;

/// Commands sent from `deskmatctl`, `deskmat-settings`, `chlo`, or `omniput`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcCommand {
    Ping,
    Status,
    LauncherToggle,
    LauncherOpen,
    LauncherClose,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    MicrophoneMute,
    VolumePanelToggle,
    BrightnessUp,
    BrightnessDown,
    BrightnessPanelToggle,
    PowerMenuToggle,
    Lock,
    MediaPanelToggle,
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    NotificationsToggle,
    NotificationsClear,
    ReloadConfig,
    OpenSettings,
}

/// Responses returned by the `deskmat` daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Ok {
        message: String,
    },
    ShellStatus {
        launcher_open: bool,
        notification_count: usize,
        app_count: usize,
    },
    Error {
        message: String,
    },
}

/// Default per-user IPC socket path (`$XDG_RUNTIME_DIR/deskmat.sock`).
pub fn default_socket_path() -> PathBuf {
    if let Some(runtime_dir) = env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(runtime_dir).join("deskmat.sock");
    }
    PathBuf::from("/tmp").join("deskmat.sock")
}

/// Send a single [`IpcCommand`] to the running `deskmat` daemon and read the response.
pub async fn send_command(path: &Path, command: &IpcCommand) -> Result<IpcResponse> {
    let stream = UnixStream::connect(path).await.with_context(|| {
        format!(
            "Failed to connect to deskmat IPC socket at {}",
            path.display()
        )
    })?;
    let (reader, mut writer) = stream.into_split();

    let mut line = serde_json::to_string(command).context("Failed to serialize IPC command")?;
    line.push('\n');
    writer
        .write_all(line.as_bytes())
        .await
        .context("Failed to write IPC command")?;
    writer
        .flush()
        .await
        .context("Failed to flush IPC command")?;

    let mut buf = String::new();
    let mut reader = BufReader::new(reader);
    let n = reader
        .read_line(&mut buf)
        .await
        .context("Failed to read IPC response")?;
    if n == 0 {
        anyhow::bail!("deskmat IPC connection closed before sending a response");
    }

    let response: IpcResponse =
        serde_json::from_str(buf.trim()).context("Failed to parse IPC response")?;
    Ok(response)
}

/// Bind a Unix domain socket listener at `path` (removing any stale socket file).
pub fn bind_listener(path: &Path) -> Result<UnixListener> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create IPC socket dir {}", parent.display()))?;
    }
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    UnixListener::bind(path)
        .with_context(|| format!("Failed to bind IPC socket at {}", path.display()))
}

/// Serve incoming IPC connections indefinitely using `handler`.
pub async fn serve<F, R>(listener: UnixListener, handler: F)
where
    F: Fn(IpcCommand) -> R + Send + Sync + 'static,
    R: Future<Output = IpcResponse> + Send,
{
    let handler = std::sync::Arc::new(handler);
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(pair) => pair,
            Err(e) => {
                warn!("IPC accept error: {e}");
                continue;
            }
        };
        let handler = handler.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_connection(stream, handler).await {
                warn!("IPC client error: {e}");
            }
        });
    }
}

async fn handle_connection<F, R>(stream: UnixStream, handler: std::sync::Arc<F>) -> Result<()>
where
    F: Fn(IpcCommand) -> R,
    R: Future<Output = IpcResponse>,
{
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let mut line = String::new();
    let n = reader.read_line(&mut line).await?;
    if n == 0 {
        return Ok(());
    }

    let response = match serde_json::from_str::<IpcCommand>(line.trim()) {
        Ok(cmd) => handler(cmd).await,
        Err(e) => IpcResponse::Error {
            message: format!("Invalid command: {e}"),
        },
    };

    let mut out = serde_json::to_string(&response)?;
    out.push('\n');
    writer.write_all(out.as_bytes()).await?;
    writer.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_json_roundtrip() {
        let cmd = IpcCommand::LauncherToggle;
        let json = serde_json::to_string(&cmd).unwrap();
        let decoded: IpcCommand = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, cmd);
    }

    #[tokio::test]
    async fn client_server_roundtrip_over_unix_socket() {
        let sock_path =
            std::env::temp_dir().join(format!("deskmat-ipc-test-{}.sock", std::process::id()));
        let listener = bind_listener(&sock_path).unwrap();

        let server = tokio::spawn(serve(listener, |cmd| async move {
            match cmd {
                IpcCommand::Ping => IpcResponse::Ok {
                    message: "pong".into(),
                },
                IpcCommand::Status => IpcResponse::ShellStatus {
                    launcher_open: true,
                    notification_count: 2,
                    app_count: 42,
                },
                _ => IpcResponse::Ok {
                    message: "ok".into(),
                },
            }
        }));

        let ping = send_command(&sock_path, &IpcCommand::Ping).await.unwrap();
        assert_eq!(
            ping,
            IpcResponse::Ok {
                message: "pong".into()
            }
        );

        let status = send_command(&sock_path, &IpcCommand::Status).await.unwrap();
        assert_eq!(
            status,
            IpcResponse::ShellStatus {
                launcher_open: true,
                notification_count: 2,
                app_count: 42,
            }
        );

        server.abort();
        let _ = fs::remove_file(&sock_path);
    }
}
