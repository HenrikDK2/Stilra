//! What rail clicks do: queued by input, run with the desktop and the dock model.

use crate::{
    app_menu::MenuAction,
    widgets::{Kind, Rail},
};

pub enum RailAction {
    /// Go to workspace 1..=10.
    Workspace(usize),
    /// Start the installed app with this desktop file ID.
    Launch(String),
    /// Focus an app's window (the next one when it already has focus).
    Activate(Vec<String>, Option<u64>),
    /// Focus the next (`true`) or previous window of an app, wrapping.
    Cycle(Vec<String>, bool),
    /// Go to the next (`true`) or previous shown workspace.
    StepWorkspace(bool),
    NextLayout,
    /// Open the context menu of the app tile at this widget index.
    OpenMenu {
        index: usize,
        serial: u32,
    },
    Menu(MenuAction),
    TraySettings {
        index: usize,
        serial: u32,
        keyboard: bool,
    },
}

/// The action of a primary click (or Enter) on rail widget `index`; `None` for controls
/// without one.
pub fn primary(rail: &Rail, index: usize, origin: Option<u64>) -> Option<RailAction> {
    match rail.widgets[index].kind {
        Kind::Cell(_) => rail.workspace_at(index).map(RailAction::Workspace),
        Kind::Dock(windows) => {
            let app = rail.app_at(index)?;

            if windows.count > 0 {
                Some(RailAction::Activate(app.ids.clone(), origin))
            } else {
                (app.installed || app.missing.is_some())
                    .then(|| RailAction::Launch(app.key.clone()))
            }
        }
        _ => None,
    }
}

/// The action of a middle click on widget `index`: another window of the app.
pub fn middle(rail: &Rail, index: usize) -> Option<RailAction> {
    let app = rail.app_at(index)?;

    (app.installed || app.missing.is_some()).then(|| RailAction::Launch(app.key.clone()))
}
