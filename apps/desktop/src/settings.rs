//! Opens the settings application.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::programs;

const PROGRAM: &str = "deskmat-settings";

/// Open it for the configuration at `config`.
pub fn open(config: &Path) -> Result<()> {
    let program = programs::find(PROGRAM);
    let mut child = Command::new(&program)
        .arg("--config")
        .arg(config)
        .spawn()
        .with_context(|| format!("Failed to start {}", program.display()))?;
    // Someone has to wait for it, or it stays a zombie after it ends.
    std::thread::spawn(move || child.wait());
    Ok(())
}
