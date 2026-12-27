//! Hyprland IPC client and event listener.

use std::env;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use deskmat_core::events::ShellEvent;
use deskmat_core::models::Workspace;
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout_at};
use tracing::info;

/// Events come in bursts; this long after the first, the state is asked for once.
const BURST: Duration = Duration::from_millis(20);

#[derive(Debug, Deserialize)]
struct RawWorkspace {
    /// Hyprland leaves it out for workspaces that have a name only.
    id: Option<i32>,
    name: String,
    #[serde(default)]
    monitor: String,
    #[serde(default)]
    windows: u32,
    #[serde(default, rename = "lastwindowtitle")]
    window_title: String,
}

#[derive(Debug, Deserialize)]
struct RawMonitor {
    name: String,
    #[serde(rename = "activeWorkspace")]
    shown: RawShown,
}

#[derive(Debug, Deserialize)]
struct RawShown {
    name: String,
}

/// Client for the Hyprland the shell runs in.
#[derive(Debug, Clone)]
pub struct HyprlandService {
    /// Where its sockets are.
    dir: Option<PathBuf>,
}

impl HyprlandService {
    pub fn new() -> Self {
        let dir = env::var_os("XDG_RUNTIME_DIR")
            .zip(env::var_os("HYPRLAND_INSTANCE_SIGNATURE"))
            .map(|(runtime, instance)| PathBuf::from(runtime).join("hypr").join(instance));
        Self { dir }
    }

    async fn connect(&self, socket: &str) -> Result<UnixStream> {
        let path = self
            .dir
            .as_ref()
            .context("The shell does not run in Hyprland")?
            .join(socket);
        UnixStream::connect(&path)
            .await
            .with_context(|| format!("Failed to connect to {}", path.display()))
    }

    async fn ask(&self, request: &str) -> Result<String> {
        let mut stream = self.connect(".socket.sock").await?;
        stream.write_all(request.as_bytes()).await?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await?;
        Ok(answer)
    }

    /// Switch to the workspace `selector` names: a number, or `name:` and a name.
    pub async fn switch_workspace(&self, selector: &str) -> Result<()> {
        self.dispatch(
            &format!("hl.dsp.focus({{ workspace = {} }})", lua_string(selector)),
            &format!("workspace {selector}"),
        )
        .await
    }

    /// Bring the window of the application `class` to the front, wherever it is.
    pub async fn focus_window(&self, class: &str) -> Result<()> {
        let selector = format!("class:^({class})$");
        self.dispatch(
            &format!("hl.dsp.focus({{ window = {} }})", lua_string(&selector)),
            &format!("focuswindow {selector}"),
        )
        .await
    }

    /// Which of the two forms Hyprland takes depends on the language of its
    /// configuration, which it does not tell.
    async fn dispatch(&self, lua: &str, plain: &str) -> Result<()> {
        let mut refused = Vec::new();
        for form in [lua, plain] {
            let answer = self.ask(&format!("dispatch {form}")).await?;
            if answer.trim() == "ok" {
                return Ok(());
            }
            refused.push(answer.trim().to_string());
        }
        bail!("Hyprland refused: {}", refused.join(" / "))
    }

    /// Every workspace but the special ones, which overlay the others.
    pub async fn workspaces(&self) -> Result<Vec<Workspace>> {
        read_workspaces(
            &self.ask("j/workspaces").await?,
            &self.ask("j/monitors").await?,
        )
    }

    /// Report the workspaces now and after every change, until the
    /// compositor goes or nobody listens.
    pub async fn run(&self, events: mpsc::Sender<ShellEvent>) -> Result<()> {
        let mut lines = BufReader::new(self.connect(".socket2.sock").await?).lines();
        info!("Following Hyprland");
        loop {
            events
                .send(ShellEvent::WorkspacesChanged(self.workspaces().await?))
                .await?;
            loop {
                let Some(line) = lines.next_line().await? else {
                    return Ok(());
                };
                if changes_workspaces(&line) {
                    break;
                }
            }
            let end = Instant::now() + BURST;
            while let Ok(line) = timeout_at(end, lines.next_line()).await {
                if line?.is_none() {
                    return Ok(());
                }
            }
        }
    }
}

impl Default for HyprlandService {
    fn default() -> Self {
        Self::new()
    }
}

fn read_workspaces(workspaces: &str, monitors: &str) -> Result<Vec<Workspace>> {
    let workspaces: Vec<RawWorkspace> =
        serde_json::from_str(workspaces).context("Hyprland's workspaces are not as expected")?;
    let monitors: Vec<RawMonitor> =
        serde_json::from_str(monitors).context("Hyprland's monitors are not as expected")?;
    let mut workspaces: Vec<Workspace> = workspaces
        .into_iter()
        .filter(|raw| !raw.name.starts_with("special"))
        .map(|raw| Workspace {
            is_shown: monitors
                .iter()
                .any(|monitor| monitor.name == raw.monitor && monitor.shown.name == raw.name),
            // Older versions make up negative ids for those with a name only.
            id: raw.id.filter(|id| *id > 0),
            name: raw.name,
            monitor: raw.monitor,
            windows_count: raw.windows,
            window_title: raw.window_title,
        })
        .collect();
    // Numbers first, then names.
    workspaces
        .sort_by(|a, b| (a.id.is_none(), a.id, &a.name).cmp(&(b.id.is_none(), b.id, &b.name)));
    Ok(workspaces)
}

/// Whether an event line (`EVENT>>DATA`) is about what the bar shows.
fn changes_workspaces(line: &str) -> bool {
    let event = line.split(">>").next().unwrap_or_default();
    matches!(
        event,
        "workspace"
            | "createworkspace"
            | "destroyworkspace"
            | "moveworkspace"
            | "renameworkspace"
            | "focusedmon"
            | "monitoradded"
            | "monitorremoved"
            | "openwindow"
            | "closewindow"
            | "movewindow"
            | "activewindow"
            | "windowtitle"
    )
}

fn lua_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_monitor_shows_its_own_workspace() {
        // As Hyprland 0.57 answers: names only have no id.
        let workspaces = r#"[
            {"address":"21","id":21,"type":"normal","name":"21","monitor":"B","windows":2,"lastwindowtitle":"Paint"},
            {"address":"special:x","type":"special","name":"special:x","monitor":"A","windows":1},
            {"address":"mail","type":"named","name":"mail","monitor":"A","windows":0},
            {"address":"1","id":1,"type":"normal","name":"1","monitor":"A","windows":1,"lastwindowtitle":"Files"}
        ]"#;
        let monitors = r#"[
            {"id":0,"name":"A","activeWorkspace":{"id":1,"name":"1"},"focused":true},
            {"id":1,"name":"B","activeWorkspace":{"id":21,"name":"21"},"focused":false}
        ]"#;
        let read = read_workspaces(workspaces, monitors).unwrap();
        let seen: Vec<_> = read
            .iter()
            .map(|w| (w.id, w.name.as_str(), w.monitor.as_str(), w.is_shown))
            .collect();
        assert_eq!(
            seen,
            [
                (Some(1), "1", "A", true),
                (Some(21), "21", "B", true),
                (None, "mail", "A", false),
            ]
        );
        assert_eq!(read[1].window_title, "Paint");
    }

    #[test]
    fn only_events_the_bar_shows_count() {
        assert!(changes_workspaces("workspace>>3"));
        assert!(changes_workspaces("windowtitle>>5baa"));
        assert!(!changes_workspaces("activelayout>>a,b"));
    }

    #[test]
    fn names_stay_inside_their_string() {
        assert_eq!(lua_string(r#"name:a"b\c"#), r#""name:a\"b\\c""#);
    }
}
