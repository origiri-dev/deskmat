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
    /// The title of the window that has, or last had, the focus on it.
    pub window_title: String,
    /// Its output shows it.
    pub is_shown: bool,
}
