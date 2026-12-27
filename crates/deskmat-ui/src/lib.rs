//! `deskmat-ui`: Slint UI components, themes, and presentation models for `deskmat`.

slint::include_modules!();

mod adapters;
pub mod theme;

pub use theme::Appearance;
