//! `deskmat-core` models as Slint shows them.

use deskmat_core::models::Workspace;

use crate::WorkspaceItem;

impl From<&Workspace> for WorkspaceItem {
    fn from(workspace: &Workspace) -> Self {
        Self {
            selector: match workspace.id {
                Some(id) => id.to_string().into(),
                None => format!("name:{}", workspace.name).into(),
            },
            name: workspace.name.as_str().into(),
            is_active: workspace.is_shown,
            windows_count: workspace.windows_count as i32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_is_switched_to_by_number_or_name() {
        let selector = |id, name: &str| {
            WorkspaceItem::from(&Workspace {
                id,
                name: name.into(),
                ..Workspace::default()
            })
            .selector
        };
        assert_eq!(selector(Some(3), "web"), "3");
        assert_eq!(selector(None, "mail"), "name:mail");
    }
}
