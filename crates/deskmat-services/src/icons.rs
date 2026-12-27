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
    use super::value_in;

    #[test]
    fn a_setting_is_read_from_its_own_section() {
        let text = "[General]\nTheme=no\n[Icons]\nTheme = Papirus\n[Other]\nTheme=no\n";
        assert_eq!(value_in(text, "[Icons]", "Theme"), Some("Papirus"));
        assert_eq!(value_in(text, "[Icons]", "Other"), None);
        assert_eq!(value_in(text, "[Gone]", "Theme"), None);
    }
}
