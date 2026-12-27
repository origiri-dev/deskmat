//! Hyprland IPC client and event listener.

use std::env;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use deskmat_core::events::ShellEvent;
use deskmat_core::models::{AppWindow, Workspace};
use serde::Deserialize;
use serde::de::DeserializeOwned;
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
}

#[derive(Debug, Deserialize)]
struct RawMonitor {
    id: i64,
    name: String,
    #[serde(rename = "activeWorkspace")]
    shown: RawName,
    /// The special workspace over the other one, if any.
    #[serde(default, rename = "specialWorkspace")]
    over: RawName,
    #[serde(default)]
    focused: bool,
}

impl RawMonitor {
    fn shows(&self, workspace: &str) -> bool {
        self.shown.name == workspace || self.over.name == workspace
    }
}

#[derive(Debug, Default, Deserialize)]
struct RawName {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct RawWindow {
    address: String,
    #[serde(default)]
    class: String,
    #[serde(default, rename = "initialClass")]
    initial_class: String,
    #[serde(default)]
    title: String,
    workspace: RawName,
    monitor: i64,
    #[serde(rename = "focusHistoryID")]
    age: i64,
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
    pub async fn focus_application(&self, class: &str) -> Result<()> {
        self.focus(&format!("class:^({class})$")).await
    }

    /// Bring the window at `address` to the front, wherever it is.
    pub async fn focus_window(&self, address: &str) -> Result<()> {
        self.focus(&format!("address:{address}")).await
    }

    /// Ask the window at `address` to close.
    pub async fn close_window(&self, address: &str) -> Result<()> {
        let selector = format!("address:{address}");
        self.dispatch(
            &format!(
                "hl.dsp.window.close({{ window = {} }})",
                lua_string(&selector)
            ),
            &format!("closewindow {selector}"),
        )
        .await
    }

    /// End the session.
    pub async fn exit(&self) -> Result<()> {
        self.dispatch("hl.dsp.exit()", "exit").await
    }

    async fn focus(&self, selector: &str) -> Result<()> {
        self.dispatch(
            &format!("hl.dsp.focus({{ window = {} }})", lua_string(selector)),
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

    /// Every workspace but the special ones, which overlay the others, and
    /// every window.
    async fn desktop(&self) -> Result<(Vec<Workspace>, Vec<AppWindow>)> {
        let monitors = read(&self.ask("j/monitors").await?, "monitors")?;
        let workspaces = read(&self.ask("j/workspaces").await?, "workspaces")?;
        let windows = read(&self.ask("j/clients").await?, "windows")?;
        Ok((
            read_workspaces(workspaces, &monitors),
            read_windows(windows, &monitors),
        ))
    }

    /// Report the workspaces and the windows now and after every change, until the
    /// compositor goes or nobody listens.
    pub async fn run(&self, events: mpsc::Sender<ShellEvent>) -> Result<()> {
        let mut lines = BufReader::new(self.connect(".socket2.sock").await?).lines();
        info!("Following Hyprland");
        loop {
            let (workspaces, windows) = self.desktop().await?;
            events
                .send(ShellEvent::WorkspacesChanged(workspaces))
                .await?;
            events.send(ShellEvent::WindowsChanged(windows)).await?;
            loop {
                let Some(line) = lines.next_line().await? else {
                    return Ok(());
                };
                if changes_desktop(&line) {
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

fn read<T: DeserializeOwned>(answer: &str, of: &str) -> Result<Vec<T>> {
    serde_json::from_str(answer).with_context(|| format!("Hyprland's {of} are not as expected"))
}

fn read_windows(windows: Vec<RawWindow>, monitors: &[RawMonitor]) -> Vec<AppWindow> {
    windows
        .into_iter()
        .map(|raw| {
            let monitor = monitors.iter().find(|monitor| monitor.id == raw.monitor);
            AppWindow {
                address: raw.address,
                class: if raw.class.is_empty() {
                    raw.initial_class
                } else {
                    raw.class
                },
                title: raw.title,
                is_shown: monitor.is_some_and(|monitor| monitor.shows(&raw.workspace.name)),
                monitor: monitor
                    .map(|monitor| monitor.name.clone())
                    .unwrap_or_default(),
                // One that never had the focus has a negative number.
                age: u32::try_from(raw.age).unwrap_or(u32::MAX),
            }
        })
        .collect()
}

fn read_workspaces(workspaces: Vec<RawWorkspace>, monitors: &[RawMonitor]) -> Vec<Workspace> {
    let shows = |raw: &RawWorkspace| {
        monitors
            .iter()
            .find(|monitor| monitor.name == raw.monitor && monitor.shown.name == raw.name)
    };
    let mut workspaces: Vec<Workspace> = workspaces
        .into_iter()
        .filter(|raw| !raw.name.starts_with("special"))
        .map(|raw| Workspace {
            is_shown: shows(&raw).is_some(),
            is_in_use: shows(&raw).is_some_and(|monitor| monitor.focused),
            // Older versions make up negative ids for those with a name only.
            id: raw.id.filter(|id| *id > 0),
            name: raw.name,
            monitor: raw.monitor,
            windows_count: raw.windows,
        })
        .collect();
    // Numbers first, then names.
    workspaces
        .sort_by(|a, b| (a.id.is_none(), a.id, &a.name).cmp(&(b.id.is_none(), b.id, &b.name)));
    workspaces
}

/// Whether an event line (`EVENT>>DATA`) is about what the bar shows.
fn changes_desktop(line: &str) -> bool {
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
            | "activespecial"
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
            {"address":"21","id":21,"type":"normal","name":"21","monitor":"B","windows":2},
            {"address":"special:x","type":"special","name":"special:x","monitor":"A","windows":1},
            {"address":"mail","type":"named","name":"mail","monitor":"A","windows":0},
            {"address":"1","id":1,"type":"normal","name":"1","monitor":"A","windows":1}
        ]"#;
        let monitors = r#"[
            {"id":0,"name":"A","activeWorkspace":{"id":1,"name":"1"},"focused":true},
            {"id":1,"name":"B","activeWorkspace":{"id":21,"name":"21"},"focused":false}
        ]"#;
        let monitors: Vec<RawMonitor> = read(monitors, "monitors").unwrap();
        let read = read_workspaces(read(workspaces, "workspaces").unwrap(), &monitors);
        let seen: Vec<_> = read
            .iter()
            .map(|w| {
                (
                    w.id,
                    w.name.as_str(),
                    w.monitor.as_str(),
                    w.is_shown,
                    w.is_in_use,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                (Some(1), "1", "A", true, true),
                (Some(21), "21", "B", true, false),
                (None, "mail", "A", false, false),
            ]
        );
    }

    #[test]
    fn a_window_is_shown_with_its_workspace_or_the_special_one_over_it() {
        let monitors = r#"[{"id":1,"name":"B","activeWorkspace":{"id":1,"name":"1"},
            "specialWorkspace":{"address":"special:x","name":"special:x"}}]"#;
        let window = |workspace: &str, age: i32| {
            format!(
                r#"{{"address":"0x{age}","class":"","initialClass":"kitty","title":"t",
                "workspace":{{"name":"{workspace}"}},"monitor":1,"focusHistoryID":{age}}}"#
            )
        };
        let windows = format!(
            "[{},{},{}]",
            window("1", 0),
            window("special:x", 1),
            window("2", -1)
        );
        let monitors: Vec<RawMonitor> = read(monitors, "monitors").unwrap();
        let windows = read_windows(read(&windows, "windows").unwrap(), &monitors);
        let shown: Vec<bool> = windows.iter().map(|window| window.is_shown).collect();
        assert_eq!(shown, [true, true, false]);
        assert_eq!(
            (windows[0].class.as_str(), windows[0].monitor.as_str()),
            ("kitty", "B")
        );
        assert_eq!(windows[2].age, u32::MAX);
    }

    #[test]
    fn only_events_the_bar_shows_count() {
        assert!(changes_desktop("workspace>>3"));
        assert!(changes_desktop("windowtitle>>5baa"));
        assert!(!changes_desktop("activelayout>>a,b"));
    }

    #[test]
    fn names_stay_inside_their_string() {
        assert_eq!(lua_string(r#"name:a"b\c"#), r#""name:a\"b\\c""#);
    }
}
