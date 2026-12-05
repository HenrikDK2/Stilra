//! What rail clicks do: queued by input, run with the desktop and the dock model.

use crate::{State, dock::Dock, widgets::Kind};

pub enum RailAction {
    /// Go to workspace 1..=10.
    Workspace(usize),
    /// Start the installed app with this desktop file ID.
    Launch(String),
    /// Focus an app's window (the next one when it already has focus).
    Activate(Vec<String>),
}

/// The action of a primary click (or Enter) on rail widget `index`; `None` for controls
/// without one.
pub fn primary(rail: &crate::widgets::Rail, index: usize) -> Option<RailAction> {
    match rail.widgets[index].kind {
        Kind::Cell(_) => rail.workspace_at(index).map(RailAction::Workspace),
        Kind::Dock(windows) => {
            let app = rail.app_at(index)?;

            if windows.count > 0 {
                Some(RailAction::Activate(app.ids.clone()))
            } else {
                app.installed.then(|| RailAction::Launch(app.key.clone()))
            }
        }
        _ => None,
    }
}

/// The action of a middle click on widget `index`: another window of the app.
pub fn middle(rail: &crate::widgets::Rail, index: usize) -> Option<RailAction> {
    let app = rail.app_at(index)?;

    app.installed.then(|| RailAction::Launch(app.key.clone()))
}

impl State {
    /// Runs the queued rail actions of every screen.
    pub fn apply_rail_actions(&mut self, dock: &mut Dock) {
        for screen in self.screens.values_mut() {
            for action in screen.rail_actions.drain(..) {
                match action {
                    RailAction::Workspace(number) => self.desktop.switch_workspace(number),
                    RailAction::Launch(key) => {
                        dock.launch(&key);
                    }
                    RailAction::Activate(ids) => {
                        self.desktop.activate_app(&ids);
                    }
                }
            }
        }
    }
}
