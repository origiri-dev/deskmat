//! Configuration schema and loaders for `deskmat`.

use std::path::{Path, PathBuf};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Anchor position on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnchorPosition {
    Top,
    Bottom,
    Left,
    Right,
}

impl Default for AnchorPosition {
    fn default() -> Self {
        Self::Top
    }
}

/// Bar configuration settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BarConfig {
    pub position: AnchorPosition,
    pub height: u32,
    pub margin_top: i32,
    pub margin_bottom: i32,
    pub margin_left: i32,
    pub margin_right: i32,
    pub exclusive_zone: bool,
    pub opacity: f32,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            position: AnchorPosition::Top,
            height: 40,
            margin_top: 6,
            margin_bottom: 0,
            margin_left: 8,
            margin_right: 8,
            exclusive_zone: true,
            opacity: 0.95,
        }
    }
}

/// Application launcher configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub width: u32,
    pub height: u32,
    pub max_results: usize,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            width: 600,
            height: 450,
            max_results: 8,
        }
    }
}

/// Notification popup configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationConfig {
    pub max_visible: usize,
    pub default_timeout_secs: u32,
    pub width: u32,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            max_visible: 5,
            default_timeout_secs: 5,
            width: 360,
        }
    }
}

/// Root configuration for `deskmat`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeskmatConfig {
    pub bar: BarConfig,
    pub launcher: LauncherConfig,
    pub notifications: NotificationConfig,
}

impl DeskmatConfig {
    /// Load configuration from a specified TOML file path.
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self> {
        let content = std::fs::read_to_string(path.as_ref())
            .map_err(|e| CoreError::Config(format!("Failed to read {}: {e}", path.as_ref().display())))?;
        toml::from_str(&content)
            .map_err(|e| CoreError::Config(format!("Failed to parse config: {e}")))
    }

    /// Load configuration from default standard XDG locations, or return default config.
    pub fn load_or_default() -> Self {
        if let Some(path) = Self::default_config_path() {
            if path.exists() {
                if let Ok(config) = Self::load_from_file(&path) {
                    tracing::info!("Loaded configuration from {}", path.display());
                    return config;
                }
            }
        }
        tracing::info!("Using default configuration");
        Self::default()
    }

    /// Save configuration atomically as TOML to `path`.
    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                CoreError::Config(format!("Failed to create {}: {e}", parent.display()))
            })?;
        }
        let content = toml::to_string_pretty(self)
            .map_err(|e| CoreError::Config(format!("Failed to serialize config: {e}")))?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, content).map_err(|e| {
            CoreError::Config(format!("Failed to write {}: {e}", tmp.display()))
        })?;
        std::fs::rename(&tmp, path).map_err(|e| {
            CoreError::Config(format!("Failed to replace {}: {e}", path.display()))
        })?;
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
        assert_eq!(config.bar.position, AnchorPosition::Top);
        assert_eq!(config.bar.height, 40);
        assert_eq!(config.launcher.width, 600);
    }

    #[test]
    fn test_config_roundtrip() {
        let config = DeskmatConfig::default();
        let toml_str = toml::to_string(&config).expect("Serialize toml");
        let parsed: DeskmatConfig = toml::from_str(&toml_str).expect("Deserialize toml");
        assert_eq!(parsed.bar.height, config.bar.height);
    }
}
