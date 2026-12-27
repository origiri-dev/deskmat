//! XDG desktop entries (`.desktop` files).

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// An application the user can launch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopApp {
    /// Desktop file id, without `.desktop`.
    pub id: String,
    /// In the user's language where the entry has it.
    pub name: String,
    pub comment: Option<String>,
    pub exec: String,
    pub icon: Option<String>,
    pub working_dir: Option<PathBuf>,
    pub terminal: bool,
    /// Other words it is found by: its untranslated name, generic name and keywords.
    pub keywords: Vec<String>,
}

/// Every application installed for the user, by name.
pub fn scan_applications() -> Vec<DesktopApp> {
    scan_in(&application_dirs(), &languages())
}

/// The application directories, most important first.
fn application_dirs() -> Vec<PathBuf> {
    let set = |name| env::var_os(name).filter(|value| !value.is_empty());
    let home = set("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    let shared = set("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(env::split_paths(&shared))
        .map(|dir| dir.join("applications"))
        .collect()
}

/// The keys' locale suffixes to look for, best first: `ja_JP`, then `ja`.
fn languages() -> Vec<String> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    let locale = locale.split(['.', '@']).next().unwrap_or_default();
    let mut languages = vec![locale.to_string()];
    if let Some((language, _)) = locale.split_once('_') {
        languages.push(language.to_string());
    }
    languages
}

fn scan_in(dirs: &[PathBuf], languages: &[String]) -> Vec<DesktopApp> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for dir in dirs {
        collect(dir, dir, languages, &mut seen, &mut apps);
    }
    apps.sort_by_cached_key(|app| app.name.to_lowercase());
    apps
}

fn collect(
    root: &Path,
    dir: &Path,
    languages: &[String],
    seen: &mut HashSet<String>,
    apps: &mut Vec<DesktopApp>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.is_dir() {
            collect(root, &path, languages, seen, apps);
            continue;
        }
        if path
            .extension()
            .is_none_or(|extension| extension != "desktop")
        {
            continue;
        }
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let id = relative
            .with_extension("")
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "-");
        // An entry hides those of the same id in less important directories,
        // even when it says not to show the application.
        if !seen.insert(id.clone()) {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            apps.extend(parse(&id, &text, languages));
        }
    }
}

/// Read an entry; `None` if it is not an application to show.
fn parse(id: &str, text: &str, languages: &[String]) -> Option<DesktopApp> {
    let entry: Vec<(&str, &str)> = text
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
        .collect();
    let get = |key: &str| {
        entry
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| *value)
            .filter(|value| !value.is_empty())
    };
    let localized = |key: &str| {
        languages
            .iter()
            .find_map(|language| get(&format!("{key}[{language}]")))
            .or_else(|| get(key))
    };
    let is_set = |key| get(key) == Some("true");

    if get("Type") != Some("Application") || is_set("NoDisplay") || is_set("Hidden") {
        return None;
    }

    let mut keywords: Vec<String> = [get("Name"), get("GenericName"), localized("GenericName")]
        .into_iter()
        .flatten()
        .chain(
            [get("Keywords"), localized("Keywords")]
                .into_iter()
                .flatten()
                .flat_map(|list| list.split(';')),
        )
        .filter(|word| !word.is_empty())
        .map(unescape)
        .collect();
    keywords.dedup();

    Some(DesktopApp {
        id: id.to_string(),
        name: unescape(localized("Name")?),
        comment: localized("Comment").map(unescape),
        exec: unescape(get("Exec")?),
        icon: get("Icon").map(unescape),
        working_dir: get("Path").map(|path| PathBuf::from(unescape(path))),
        terminal: is_set("Terminal"),
        keywords,
    })
}

/// Resolve the escapes of string values.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(other) => out.extend(['\\', other]),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &str = "\
# comment
[Desktop Entry]
Type=Application
Name=Files
Name[ja]=ファイル
GenericName=File Manager
Comment=Browse files
Keywords=folder;directory;
Exec=files %U
Icon=files
Path=/tmp
[Desktop Action new]
Name=New window
Exec=files --new
";

    #[test]
    fn an_entry_reads_in_the_users_language() {
        let app = parse("files", FILES, &["ja_JP".into(), "ja".into()]).unwrap();
        assert_eq!(app.name, "ファイル");
        assert_eq!(app.comment.as_deref(), Some("Browse files"));
        assert_eq!(app.exec, "files %U");
        assert_eq!(app.working_dir, Some("/tmp".into()));
        assert_eq!(
            app.keywords,
            [
                "Files",
                "File Manager",
                "folder",
                "directory",
                "folder",
                "directory"
            ]
        );
        assert_eq!(parse("files", FILES, &["fr".into()]).unwrap().name, "Files");
    }

    #[test]
    fn hidden_entries_and_links_are_no_applications() {
        for text in [
            "[Desktop Entry]\nType=Application\nName=A\nExec=a\nNoDisplay=true\n",
            "[Desktop Entry]\nType=Application\nName=A\nExec=a\nHidden=true\n",
            "[Desktop Entry]\nType=Link\nName=A\nURL=https://example.com\n",
        ] {
            assert_eq!(parse("a", text, &[]), None);
        }
    }

    #[test]
    fn escapes_resolve() {
        assert_eq!(unescape(r"a\sb\\c\n"), "a b\\c\n");
    }
}
