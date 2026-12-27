//! One settings window at a time.

use std::env;
use std::fs::{File, TryLockError};
use std::path::PathBuf;

use anyhow::{Context, Result};
use deskmat_services::hyprland::HyprlandService;

/// The application id of the window.
pub const APP_ID: &str = "deskmat-settings";

/// Held while the window is open. The system lets go of it when the process
/// ends, however it ends.
pub struct Only(#[allow(dead_code)] File);

/// Become the only one, or `None` if there is one already.
pub fn claim() -> Result<Option<Only>> {
    let dir = env::var_os("XDG_RUNTIME_DIR").map_or_else(env::temp_dir, PathBuf::from);
    let path = dir.join("deskmat-settings.lock");
    let file = File::create(&path).with_context(|| format!("Failed to use {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Only(file))),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error).context("Failed to lock"),
    }
}

/// Bring the one that is open to the front.
pub fn show_other() -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(HyprlandService::new().focus_application(APP_ID))
        .context("The settings are open already, but could not be brought to the front")
}
