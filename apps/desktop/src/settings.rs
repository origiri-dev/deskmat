//! Opens the settings application.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

const PROGRAM: &str = "deskmat-settings";

/// Open it for the configuration at `config`.
pub fn open(config: &Path) -> Result<()> {
    let program = program();
    let mut child = Command::new(&program)
        .arg("--config")
        .arg(config)
        .spawn()
        .with_context(|| format!("Failed to start {}", program.display()))?;
    // Someone has to wait for it, or it stays a zombie after it ends.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The one installed or built with this shell, else the one in `PATH`.
fn program() -> PathBuf {
    env::current_exe()
        .ok()
        .map(|shell| shell.with_file_name(PROGRAM))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PROGRAM.into())
}
