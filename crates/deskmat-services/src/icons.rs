//! Finds icons by name in the desktop's icon theme.

use std::path::{Path, PathBuf};

use directories::BaseDirs;

/// Looks icons up in the theme the desktop is set to.
#[derive(Debug, Clone)]
pub struct IconTheme(Option<String>);

impl IconTheme {
    /// The theme Qt applications use, else the one GTK applications use.
    pub fn detect() -> Self {
        Self(BaseDirs::new().and_then(|dirs| {
            let config = dirs.config_dir();
            setting(&config.join("kdeglobals"), "[Icons]", "Theme").or_else(|| {
                setting(
                    &config.join("gtk-3.0/settings.ini"),
                    "[Settings]",
                    "gtk-icon-theme-name",
                )
            })
        }))
    }

    /// The file of the icon called `name`, which may also be a path.
    pub fn find(&self, name: &str, size: u16) -> Option<PathBuf> {
        if name.starts_with('/') {
            return Some(PathBuf::from(name)).filter(|path| path.is_file());
        }
        // `Icon=app.png` is common although it should name no extension.
        let name = [".png", ".svg", ".xpm"]
            .iter()
            .find_map(|extension| name.strip_suffix(extension))
            .unwrap_or(name);
        let lookup = freedesktop_icons::lookup(name).with_size(size).with_cache();
        match &self.0 {
            Some(theme) => lookup.with_theme(theme).find(),
            None => lookup.find(),
        }
        // Slint reads no XPM.
        .filter(|path| path.extension().is_none_or(|extension| extension != "xpm"))
    }
}

/// The file of the icon called `name` in `dir`, where an application keeps
/// icons of its own, as a theme or side by side.
pub fn find_in(dir: &Path, name: &str) -> Option<PathBuf> {
    /// Deeper than any theme goes.
    const DEPTH: usize = 5;

    let mut found: Option<(PathBuf, u64)> = None;
    let mut dirs = vec![(dir.to_path_buf(), DEPTH)];
    while let Some((dir, depth)) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 1 {
                    dirs.push((path, depth - 1));
                }
                continue;
            }
            // Not `file_stem`: many icons are named like `org.app.Name`.
            let file = entry.file_name();
            let size = match file.to_str().and_then(|file| file.strip_prefix(name)) {
                // It is sharp at every size.
                Some(".svg") => u64::MAX,
                // The file with more in it is the larger picture.
                Some(".png") => entry.metadata().map_or(0, |data| data.len()),
                _ => continue,
            };
            if found.as_ref().is_none_or(|(_, best)| size > *best) {
                found = Some((path, size));
            }
        }
    }
    found.map(|(path, _)| path)
}

fn setting(file: &Path, section: &str, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    value_in(&text, section, key).map(String::from)
}

fn value_in<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    text.lines()
        .map(str::trim)
        .skip_while(|line| *line != section)
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim() == key)
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_read_from_its_own_section() {
        let text = "[General]\nTheme=no\n[Icons]\nTheme = Papirus\n[Other]\nTheme=no\n";
        assert_eq!(value_in(text, "[Icons]", "Theme"), Some("Papirus"));
        assert_eq!(value_in(text, "[Icons]", "Other"), None);
        assert_eq!(value_in(text, "[Gone]", "Theme"), None);
    }

    #[test]
    fn an_application_keeps_icons_side_by_side_or_as_a_theme() {
        let dir = std::env::temp_dir().join(format!("deskmat-icons-{}", std::process::id()));
        let theme = dir.join("hicolor/32x32/apps");
        std::fs::create_dir_all(&theme).unwrap();
        std::fs::write(dir.join("a.b.png"), "small").unwrap();
        std::fs::write(theme.join("a.b.png"), "larger").unwrap();
        std::fs::write(dir.join("a.b.c.png"), "another one").unwrap();
        let found = find_in(&dir, "a.b");
        let missing = find_in(&dir, "a");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, Some(theme.join("a.b.png")));
        assert_eq!(missing, None);
    }
}
