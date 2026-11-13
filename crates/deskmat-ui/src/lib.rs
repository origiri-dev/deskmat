//! `deskmat-ui`: Slint UI components, themes, and presentation models for `deskmat`.

slint::include_modules!();

pub mod adapters;
pub mod theme;

pub use adapters::to_slint_workspaces;
pub use theme::{apply_os, apply_resolved, apply_system, follow_system, to_slint_color};
