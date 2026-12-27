//! Remembers what the user launches, to put it first.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

/// A launch counts half as much after this long.
const HALF_LIFE_SECS: f64 = 14.0 * 24.0 * 60.0 * 60.0;

/// How much each application is used, on file.
#[derive(Debug, Default)]
pub struct Usage {
    file: Option<PathBuf>,
    apps: HashMap<String, Launches>,
}

/// Launches, as a sum that decays with time.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Launches {
    score: f64,
    /// Seconds since the epoch at which `score` was right.
    at: u64,
}

impl Launches {
    fn score_at(self, now: u64) -> f64 {
        self.score * 0.5f64.powf(now.saturating_sub(self.at) as f64 / HALF_LIFE_SECS)
    }
}

impl Usage {
    /// Read `$XDG_STATE_HOME/deskmat/launches.json`; start anew if there is none.
    pub fn load() -> Self {
        let file = ProjectDirs::from("", "origiri", "deskmat")
            .and_then(|dirs| Some(dirs.state_dir()?.join("launches.json")));
        let apps = file
            .as_deref()
            .and_then(|file| fs::read_to_string(file).ok())
            .and_then(|text| match serde_json::from_str(&text) {
                Ok(apps) => Some(apps),
                Err(error) => {
                    tracing::warn!("Starting the launch history anew: {error}");
                    None
                }
            })
            .unwrap_or_default();
        Self { file, apps }
    }

    /// How much the application is used; 0 for never.
    pub fn score(&self, id: &str) -> f64 {
        self.apps
            .get(id)
            .map_or(0.0, |launches| launches.score_at(now()))
    }

    /// Note a launch.
    pub fn launched(&mut self, id: &str) -> Result<()> {
        self.launched_at(id, now());
        match &self.file {
            Some(file) => self.save(file),
            None => Ok(()),
        }
    }

    fn launched_at(&mut self, id: &str, now: u64) {
        let before = self
            .apps
            .get(id)
            .map_or(0.0, |launches| launches.score_at(now));
        self.apps.insert(
            id.to_string(),
            Launches {
                score: before + 1.0,
                at: now,
            },
        );
    }

    fn save(&self, file: &Path) -> Result<()> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let new = file.with_extension("json.tmp");
        fs::write(&new, serde_json::to_string(&self.apps)?)
            .and_then(|()| fs::rename(&new, file))
            .with_context(|| format!("Failed to write {}", file.display()))
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launches_add_up_and_fade() {
        let mut usage = Usage::default();
        usage.launched_at("a", 1_000);
        usage.launched_at("a", 1_000);
        assert_eq!(usage.apps["a"].score_at(1_000), 2.0);
        let later = 1_000 + HALF_LIFE_SECS as u64;
        assert!((usage.apps["a"].score_at(later) - 1.0).abs() < 1e-6);
        assert_eq!(usage.score("never"), 0.0);
    }
}
