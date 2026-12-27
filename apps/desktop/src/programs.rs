//! The other programs of deskmat.

use std::env;
use std::path::PathBuf;

/// The one installed or built with this shell, else the one in `PATH`.
pub fn find(name: &str) -> PathBuf {
    env::current_exe()
        .ok()
        .map(|shell| shell.with_file_name(name))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| name.into())
}
