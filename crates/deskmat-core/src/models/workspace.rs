//! Workspaces of the compositor.

/// A workspace the user can switch to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Workspace {
    /// `None` for one that has a name only.
    pub id: Option<i32>,
    pub name: String,
    /// The output it is on.
    pub monitor: String,
    pub windows_count: u32,
    /// Its output shows it.
    pub is_shown: bool,
    /// Its output shows it, and is the one the user is on.
    pub is_in_use: bool,
}
