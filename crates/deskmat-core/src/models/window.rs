//! Windows of the compositor.

/// A window of an application.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppWindow {
    /// What the compositor knows it by.
    pub address: String,
    /// Which application it belongs to, as the application says.
    pub class: String,
    pub title: String,
    /// The output it is on.
    pub monitor: String,
    /// Its output shows the workspace it is on.
    pub is_shown: bool,
    /// How many windows had the focus since it had; 0 for the one that has it.
    pub age: u32,
}
