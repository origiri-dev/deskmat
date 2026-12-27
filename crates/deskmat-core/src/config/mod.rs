//! Configuration schema and loaders for `deskmat`.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use origiri_settings::ThemeChoice;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};

use crate::error::CoreError;

/// The edge of the screen the bar sits on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarPosition {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl BarPosition {
    /// The bar runs along the side of the screen, from top to bottom.
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// Bar configuration settings. They say nothing of directions, so that they
/// stay right when the bar moves to another edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarConfig {
    pub position: BarPosition,
    /// Its height, or its width at the side of the screen.
    pub thickness: u32,
    /// Between the edge of the screen it sits on and the bar.
    pub edge_gap: i32,
    /// Between the two ends of the bar and the screen's other edges.
    pub end_gap: i32,
    /// Between the bar and the windows.
    pub window_gap: i32,
    /// Keep other windows off the bar.
    pub exclusive_zone: bool,
    /// Opacity of the bar's ground, from 0 to 1. The groups on it stay opaque.
    pub opacity: f32,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            position: BarPosition::Top,
            thickness: 40,
            edge_gap: 0,
            end_gap: 0,
            window_gap: 0,
            exclusive_zone: true,
            opacity: 0.95,
        }
    }
}

/// The applications on the bar.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskbarConfig {
    /// Those that are there even while they do not run: the names of their
    /// desktop files, without `.desktop`.
    pub pinned: Vec<String>,
}

/// Application launcher configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub width: u32,
    pub height: u32,
    /// How many applications a search shows.
    pub max_results: usize,
    /// Those that come first while nothing is searched for: the names of
    /// their desktop files, without `.desktop`.
    pub pinned: Vec<String>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            width: 600,
            height: 450,
            max_results: 8,
            pinned: Vec::new(),
        }
    }
}

/// The corner of the screen notifications pop up in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotificationPosition {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Notification popup configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationConfig {
    pub position: NotificationPosition,
    /// How many popups show at once.
    pub max_visible: usize,
    /// How long a popup stays when its application does not say.
    pub default_timeout_secs: u32,
    pub width: u32,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            position: NotificationPosition::TopRight,
            max_visible: 5,
            default_timeout_secs: 5,
            width: 360,
        }
    }
}

/// Root configuration for `deskmat`. What a file leaves out has its default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeskmatConfig {
    pub bar: BarConfig,
    pub taskbar: TaskbarConfig,
    pub launcher: LauncherConfig,
    pub notifications: NotificationConfig,
    #[serde(deserialize_with = "theme_over_default")]
    pub theme: ThemeChoice,
}

impl Default for DeskmatConfig {
    fn default() -> Self {
        Self {
            bar: BarConfig::default(),
            taskbar: TaskbarConfig::default(),
            launcher: LauncherConfig::default(),
            notifications: NotificationConfig::default(),
            theme: default_theme(),
        }
    }
}

/// The look and accent the system shows, without borders.
fn default_theme() -> ThemeChoice {
    ThemeChoice {
        border_width: "disabled".into(),
        ..ThemeChoice::default()
    }
}

/// Fill in what the file leaves out from [`default_theme`], not from
/// `ThemeChoice`'s own default.
fn theme_over_default<'de, D: Deserializer<'de>>(from: D) -> Result<ThemeChoice, D::Error> {
    let mut theme = toml::Table::try_from(default_theme()).map_err(D::Error::custom)?;
    theme.extend(toml::Table::deserialize(from)?);
    theme.try_into().map_err(D::Error::custom)
}

impl DeskmatConfig {
    /// Load configuration from a specified TOML file path.
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let content = std::fs::read_to_string(path.as_ref()).map_err(|e| {
            CoreError::Config(format!("Failed to read {}: {e}", path.as_ref().display()))
        })?;
        toml::from_str(&content)
            .map_err(|e| CoreError::Config(format!("Failed to parse config: {e}")))
    }

    /// Load the configuration at `path`, or the default one if there is no file.
    pub fn load(path: &Path) -> Result<Self, CoreError> {
        if path.exists() {
            Self::load_from_file(path)
        } else {
            Ok(Self::default())
        }
    }

    /// Save configuration atomically as TOML to `path`.
    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<(), CoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                CoreError::Config(format!("Failed to create {}: {e}", parent.display()))
            })?;
        }
        let content = toml::to_string_pretty(self)
            .map_err(|e| CoreError::Config(format!("Failed to serialize config: {e}")))?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, content)
            .map_err(|e| CoreError::Config(format!("Failed to write {}: {e}", tmp.display())))?;
        std::fs::rename(&tmp, path)
            .map_err(|e| CoreError::Config(format!("Failed to replace {}: {e}", path.display())))?;
        Ok(())
    }

    /// Standard config file path (`$XDG_CONFIG_HOME/deskmat/config.toml`).
    pub fn default_config_path() -> Option<PathBuf> {
        ProjectDirs::from("", "origiri", "deskmat")
            .map(|dirs| dirs.config_dir().join("config.toml"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = DeskmatConfig::default();
        assert_eq!(config.bar.position, BarPosition::Top);
        assert_eq!(config.bar.thickness, 40);
        assert_eq!(config.launcher.width, 600);
    }

    #[test]
    fn test_config_roundtrip() {
        let config = DeskmatConfig::default();
        let toml_str = toml::to_string(&config).expect("Serialize toml");
        let parsed: DeskmatConfig = toml::from_str(&toml_str).expect("Deserialize toml");
        assert_eq!(parsed.bar.thickness, config.bar.thickness);
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let config: DeskmatConfig =
            toml::from_str("[bar]\nthickness = 32\n[theme]\nmode = \"dark\"\n").unwrap();
        assert_eq!(config.bar.thickness, 32);
        assert_eq!(config.bar.end_gap, BarConfig::default().end_gap);
        assert_eq!(config.theme.mode, "dark");
        assert_eq!(config.theme.border_width, "disabled");
        assert_eq!(config.launcher, LauncherConfig::default());
    }
}
