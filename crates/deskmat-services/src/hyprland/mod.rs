//! Hyprland IPC client and event listener.

use std::path::PathBuf;
use anyhow::{Context, Result};
use directories::BaseDirs;
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use deskmat_core::events::ShellEvent;
use deskmat_core::models::{WindowInfo, Workspace};

/// Raw Hyprland workspace JSON response schema.
#[derive(Debug, Deserialize)]
struct HyprlandWorkspaceJson {
    id: i32,
    name: String,
    #[serde(default)]
    monitor: String,
    #[serde(default)]
    windows: u32,
}

/// Raw Hyprland active window JSON response schema.
#[derive(Debug, Deserialize)]
struct HyprlandActiveWindowJson {
    #[serde(default)]
    address: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    class: String,
    #[serde(default)]
    floating: bool,
}

/// Client for communicating with the Hyprland compositor.
pub struct HyprlandService {
    instance_signature: Option<String>,
}

impl HyprlandService {
    /// Create a new Hyprland service instance.
    pub fn new() -> Self {
        let instance_signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok();
        if instance_signature.is_none() {
            warn!("HYPRLAND_INSTANCE_SIGNATURE is not set; Hyprland IPC might not be available");
        }
        Self { instance_signature }
    }

    fn runtime_dir() -> Result<PathBuf> {
        std::env::var("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .or_else(|_| {
                BaseDirs::new()
                    .and_then(|dirs| dirs.runtime_dir().map(|p| p.to_path_buf()))
                    .context("Failed to resolve XDG runtime directory")
            })
    }

    /// Path to Hyprland's command socket (`.socket.sock`).
    pub fn command_socket_path(&self) -> Result<PathBuf> {
        let sig = self
            .instance_signature
            .as_ref()
            .context("HYPRLAND_INSTANCE_SIGNATURE not set")?;
        let runtime = Self::runtime_dir()?;
        Ok(runtime.join("hypr").join(sig).join(".socket.sock"))
    }

    /// Path to Hyprland's event stream socket (`.socket2.sock`).
    pub fn event_socket_path(&self) -> Result<PathBuf> {
        let sig = self
            .instance_signature
            .as_ref()
            .context("HYPRLAND_INSTANCE_SIGNATURE not set")?;
        let runtime = Self::runtime_dir()?;
        Ok(runtime.join("hypr").join(sig).join(".socket2.sock"))
    }

    /// Dispatch a command to Hyprland (e.g. `dispatch workspace 2`).
    pub async fn send_command(&self, cmd: &str) -> Result<String> {
        let path = self.command_socket_path()?;
        let mut stream = UnixStream::connect(&path)
            .await
            .with_context(|| format!("Failed to connect to Hyprland socket at {}", path.display()))?;

        stream.write_all(cmd.as_bytes()).await?;
        stream.shutdown().await?;

        let mut response = String::new();
        let mut reader = BufReader::new(stream);
        reader.read_to_string(&mut response).await?;
        Ok(response)
    }

    /// Switch active workspace.
    pub async fn switch_workspace(&self, workspace_id: i32) -> Result<()> {
        let cmd = format!("dispatch workspace {workspace_id}");
        let resp = self.send_command(&cmd).await?;
        debug!("Workspace switch response: {resp}");
        Ok(())
    }

    /// Query the current list of workspaces from Hyprland via `j/workspaces`.
    pub async fn query_workspaces(&self) -> Result<Vec<Workspace>> {
        let resp = self.send_command("j/workspaces").await?;
        let list: Vec<HyprlandWorkspaceJson> = serde_json::from_str(&resp)?;
        let mut workspaces: Vec<Workspace> = list
            .into_iter()
            .map(|raw| Workspace {
                id: raw.id,
                name: raw.name,
                monitor: raw.monitor,
                windows_count: raw.windows,
                is_active: false,
                is_urgent: false,
            })
            .collect();
        workspaces.sort_by_key(|w| w.id);
        Ok(workspaces)
    }

    /// Query current active window via `j/activewindow`.
    pub async fn query_active_window(&self) -> Result<Option<WindowInfo>> {
        let resp = self.send_command("j/activewindow").await?;
        if resp.trim().is_empty() || resp.trim() == "{}" {
            return Ok(None);
        }
        let raw: HyprlandActiveWindowJson = serde_json::from_str(&resp)?;
        if raw.class.is_empty() && raw.title.is_empty() {
            Ok(None)
        } else {
            Ok(Some(WindowInfo {
                address: raw.address,
                title: raw.title,
                class: raw.class,
                workspace_id: 0,
                is_fullscreen: false,
                is_floating: raw.floating,
            }))
        }
    }

    /// Start listening to Hyprland events and forwarding them to the shell event channel.
    pub async fn start_event_listener(&self, tx: mpsc::Sender<ShellEvent>) -> Result<()> {
        let path = self.event_socket_path()?;
        let stream = UnixStream::connect(&path)
            .await
            .with_context(|| format!("Failed to connect to Hyprland event socket at {}", path.display()))?;

        info!("Connected to Hyprland event socket at {}", path.display());
        let reader = BufReader::new(stream);
        let mut lines = reader.lines();

        while let Some(line) = lines.next_line().await? {
            if let Some(event) = parse_hyprland_event(&line) {
                if let Err(e) = tx.send(event).await {
                    error!("Failed to send Hyprland event: {e}");
                    break;
                }
            }
        }

        Ok(())
    }
}

impl Default for HyprlandService {
    fn default() -> Self {
        Self::new()
    }
}

/// Parse raw Hyprland event line (`EVENT>>DATA`).
pub fn parse_hyprland_event(raw: &str) -> Option<ShellEvent> {
    let (event_name, data) = raw.split_once(">>")?;
    match event_name {
        "workspace" => {
            if let Ok(id) = data.parse::<i32>() {
                Some(ShellEvent::WorkspaceChanged {
                    active_id: id,
                    workspaces: vec![Workspace::new(id, data, "")],
                })
            } else {
                None
            }
        }
        "activewindow" => {
            let (class, title) = data.split_once(',')?;
            if class.is_empty() && title.is_empty() {
                Some(ShellEvent::ActiveWindowChanged(None))
            } else {
                Some(ShellEvent::ActiveWindowChanged(Some(WindowInfo {
                    address: String::new(),
                    title: title.to_string(),
                    class: class.to_string(),
                    workspace_id: 0,
                    is_fullscreen: false,
                    is_floating: false,
                })))
            }
        }
        "focusedmon" => Some(ShellEvent::MonitorLayoutChanged),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hyprland_events() {
        let raw = "workspace>>3";
        let parsed = parse_hyprland_event(raw);
        assert!(matches!(parsed, Some(ShellEvent::WorkspaceChanged { active_id: 3, .. })));

        let raw_window = "activewindow>>kitty,fish";
        let parsed_window = parse_hyprland_event(raw_window);
        if let Some(ShellEvent::ActiveWindowChanged(Some(w))) = parsed_window {
            assert_eq!(w.class, "kitty");
            assert_eq!(w.title, "fish");
        } else {
            panic!("Expected activewindow parsed");
        }
    }
}
