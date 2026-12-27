//! Installed applications: finding, searching and launching them.

mod entry;
mod launch;
mod search;
mod usage;

pub use entry::{DesktopApp, find_by_class, scan_applications};
pub use search::search;
pub use usage::Usage;
