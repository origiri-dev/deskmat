//! Adapters converting `deskmat-core` models to Slint presentation models.

use slint::{ModelRc, SharedString, VecModel};

use deskmat_core::models::Workspace;
use crate::WorkspaceItem;

/// Convert a list of `deskmat_core::Workspace` models into a Slint `ModelRc<WorkspaceItem>`.
pub fn to_slint_workspaces(workspaces: &[Workspace]) -> ModelRc<WorkspaceItem> {
    let items: Vec<WorkspaceItem> = workspaces
        .iter()
        .map(|ws| WorkspaceItem {
            id: ws.id,
            name: SharedString::from(&ws.name),
            is_active: ws.is_active,
            is_urgent: ws.is_urgent,
            windows_count: ws.windows_count as i32,
        })
        .collect();

    ModelRc::new(VecModel::from(items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    #[test]
    fn test_workspace_conversion() {
        let ws = vec![
            Workspace {
                id: 1,
                name: "1".into(),
                monitor: "DP-1".into(),
                windows_count: 2,
                is_active: true,
                is_urgent: false,
            },
            Workspace {
                id: 2,
                name: "2".into(),
                monitor: "DP-1".into(),
                windows_count: 0,
                is_active: false,
                is_urgent: false,
            },
        ];

        let model = to_slint_workspaces(&ws);
        assert_eq!(model.row_count(), 2);
        assert_eq!(model.row_data(0).unwrap().name, "1");
        assert!(model.row_data(0).unwrap().is_active);
    }
}
