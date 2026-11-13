//! XDG Desktop Entry (`.desktop`) scanner, search, and launcher helper.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

/// Parsed metadata for a launchable desktop application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopApp {
    /// Desktop entry identifier (relative filename without `.desktop`).
    pub id: String,
    pub name: String,
    pub comment: Option<String>,
    pub exec: String,
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub terminal: bool,
}

impl DesktopApp {
    /// Strip freedesktop `Exec=` field codes (e.g. `%f`, `%F`, `%u`, `%U`, `%i`, `%c`, `%k`).
    pub fn clean_exec(&self) -> String {
        clean_exec_line(&self.exec)
    }

    /// Launch this application detached from the shell daemon.
    pub fn launch(&self) -> Result<()> {
        let cmdline = self.clean_exec();
        let parts = split_command_line(&cmdline);
        let (program, args) = parts
            .split_first()
            .context("Desktop entry Exec line is empty after stripping field codes")?;

        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("Failed to launch application '{}'", self.name))?;

        Ok(())
    }
}

/// Remove freedesktop field codes from an `Exec=` command string.
pub fn clean_exec_line(exec: &str) -> String {
    let mut out = Vec::new();
    for token in exec.split_whitespace() {
        if token.starts_with('%') && token.len() == 2 {
            let code = token.as_bytes()[1];
            if matches!(code, b'f' | b'F' | b'u' | b'U' | b'd' | b'D' | b'n' | b'N' | b'i' | b'c' | b'k' | b'v' | b'm') {
                continue;
            }
        }
        out.push(token.replace("%%", "%"));
    }
    out.join(" ")
}

/// Split a command line respecting single and double quotes.
pub fn split_command_line(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escape = false;

    for ch in input.chars() {
        if escape {
            current.push(ch);
            escape = false;
            continue;
        }
        match ch {
            '\\' if quote != Some('\'') => escape = true,
            '"' | '\'' if quote.is_none() => quote = Some(ch),
            c if Some(c) == quote => quote = None,
            c if c.is_whitespace() && quote.is_none() => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// Parse the `[Desktop Entry]` section of a `.desktop` file.
///
/// Returns `None` if the entry is not an `Application`, is marked `Hidden=true` or
/// `NoDisplay=true`, or is missing `Name=` / `Exec=`.
pub fn parse_desktop_entry(id: &str, content: &str) -> Option<DesktopApp> {
    let mut in_desktop_entry = false;
    let mut entry_type: Option<&str> = None;
    let mut name: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut comment: Option<String> = None;
    let mut icon: Option<String> = None;
    let mut categories: Vec<String> = Vec::new();
    let mut no_display = false;
    let mut hidden = false;
    let mut terminal = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "Type" => entry_type = Some(value),
            "Name" if name.is_none() => name = Some(value.to_string()),
            "Exec" => exec = Some(value.to_string()),
            "Comment" if comment.is_none() => comment = Some(value.to_string()),
            "Icon" => icon = Some(value.to_string()),
            "Categories" => {
                categories = value
                    .split(';')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect();
            }
            "NoDisplay" => no_display = value.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = value.eq_ignore_ascii_case("true"),
            "Terminal" => terminal = value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if entry_type != Some("Application") || no_display || hidden {
        return None;
    }

    Some(DesktopApp {
        id: id.to_string(),
        name: name?,
        comment,
        exec: exec?,
        icon,
        categories,
        terminal,
    })
}

/// Return standard XDG application directories in precedence order.
pub fn xdg_application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Some(data_home) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(data_home).join("applications"));
    } else if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }

    let data_dirs = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());

    for dir in data_dirs.split(':').filter(|s| !s.is_empty()) {
        dirs.push(PathBuf::from(dir).join("applications"));
    }

    dirs
}

/// Scan standard XDG application directories for launchable desktop apps.
///
/// Higher-precedence directories override lower-precedence ones sharing the same `id`.
pub fn scan_applications() -> Vec<DesktopApp> {
    scan_applications_in(&xdg_application_dirs())
}

/// Scan explicit directories for `.desktop` application entries, sorted by name.
pub fn scan_applications_in(dirs: &[PathBuf]) -> Vec<DesktopApp> {
    let mut seen_ids = HashSet::new();
    let mut apps = Vec::new();

    for dir in dirs {
        collect_desktop_files(dir, dir, &mut seen_ids, &mut apps);
    }

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

fn collect_desktop_files(
    root: &Path,
    current: &Path,
    seen_ids: &mut HashSet<String>,
    apps: &mut Vec<DesktopApp>,
) {
    let Ok(entries) = fs::read_dir(current) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_desktop_files(root, &path, seen_ids, apps);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let id = rel
            .with_extension("")
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "-");
        if seen_ids.contains(&id) {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        seen_ids.insert(id.clone());
        if let Some(app) = parse_desktop_entry(&id, &content) {
            apps.push(app);
        }
    }
}

/// Case-insensitive substring filter over app name, comment, and desktop id.
pub fn filter_applications<'a>(apps: &'a [DesktopApp], query: &str) -> Vec<&'a DesktopApp> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return apps.iter().collect();
    }

    apps.iter()
        .filter(|app| {
            app.name.to_lowercase().contains(&q)
                || app.id.to_lowercase().contains(&q)
                || app
                    .comment
                    .as_deref()
                    .is_some_and(|c| c.to_lowercase().contains(&q))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_valid_desktop_entry() {
        let sample = r#"
[Desktop Entry]
Type=Application
Name=Firefox
Comment=Web Browser
Exec=firefox %u
Icon=firefox
Categories=Network;WebBrowser;
Terminal=false
"#;
        let app = parse_desktop_entry("firefox", sample).expect("should parse");
        assert_eq!(app.id, "firefox");
        assert_eq!(app.name, "Firefox");
        assert_eq!(app.comment.as_deref(), Some("Web Browser"));
        assert_eq!(app.clean_exec(), "firefox");
        assert_eq!(app.categories, vec!["Network", "WebBrowser"]);
        assert!(!app.terminal);
    }

    #[test]
    fn ignore_hidden_and_nodisplay_entries() {
        let nodisplay = "[Desktop Entry]\nType=Application\nName=Helper\nExec=helper\nNoDisplay=true\n";
        let hidden = "[Desktop Entry]\nType=Application\nName=Old\nExec=old\nHidden=true\n";
        let link = "[Desktop Entry]\nType=Link\nName=Site\nURL=https://example.com\n";

        assert!(parse_desktop_entry("helper", nodisplay).is_none());
        assert!(parse_desktop_entry("old", hidden).is_none());
        assert!(parse_desktop_entry("site", link).is_none());
    }

    #[test]
    fn split_command_line_handles_quotes() {
        let parts = split_command_line(r#"env "FOO=bar baz" 'my app' --flag"#);
        assert_eq!(parts, vec!["env", "FOO=bar baz", "my app", "--flag"]);
    }

    #[test]
    fn filter_matches_name_id_and_comment() {
        let apps = vec![
            DesktopApp {
                id: "org.mozilla.firefox".into(),
                name: "Firefox".into(),
                comment: Some("Browse the web".into()),
                exec: "firefox".into(),
                icon: None,
                categories: vec![],
                terminal: false,
            },
            DesktopApp {
                id: "foot".into(),
                name: "Foot".into(),
                comment: Some("Wayland terminal".into()),
                exec: "foot".into(),
                icon: None,
                categories: vec![],
                terminal: false,
            },
        ];

        assert_eq!(filter_applications(&apps, "web").len(), 1);
        assert_eq!(filter_applications(&apps, "web")[0].name, "Firefox");
        assert_eq!(filter_applications(&apps, "FOOT").len(), 1);
        assert_eq!(filter_applications(&apps, "").len(), 2);
    }
}
