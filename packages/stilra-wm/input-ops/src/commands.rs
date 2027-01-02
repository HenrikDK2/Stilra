use crate::layouts::{LayoutState as _, LayoutStateParent as _};
use wm_capture_ops::share::actions::ShareActions as _;
use wm_core_api::action::Action;
use wm_profile_report_api::ux;
use wm_proto_base::config::notice::ConfigNoticeStateApi as _;
use wm_shell_proto::foreign_toplevel::requests::ForeignRequestState as _;
use wm_state::State;
use wm_window_ops::arrange::ArrangeState as _;
use wm_window_ops::drag::DragState as _;
use wm_window_ops::drag::float::DragFloatState as _;
use wm_window_ops::overview::OverviewControlState as _;
use wm_window_ops::panel::PanelState as _;

trait CommandState {
    /// Closes the focused toplevel. A focused layer surface (panel, launcher)
    /// is never closed; the current workspace window is closed instead.
    fn close_toplevel(&mut self);
}

impl CommandState for State {
    fn close_toplevel(&mut self) {
        let focused_toplevel = self
            .surfaces
            .iter()
            .find(|s| Some(&s.obj) == self.focused.as_ref())
            .filter(|s| s.x.window.is_some() || s.window.toplevel.is_some());
        let target = match focused_toplevel {
            Some(surface) => Some(surface),
            None => self.model.current().and_then(|id| {
                self.surfaces
                    .iter()
                    .find(|s| s.id == id && (s.x.window.is_some() || s.window.toplevel.is_some()))
            }),
        };

        let Some(surface) = target else {
            return;
        };

        if let Some(id) = surface.x.window {
            self.x.close.push(id);
        } else if let Some(top) = &surface.window.toplevel {
            top.close()
        }
    }
}

pub trait ActionState {
    fn execute(&mut self, action: Action);
}

impl ActionState for State {
    fn execute(&mut self, action: Action) {
        // A locked session runs no command, whoever asks (keys, panel, portal). Only its
        // keyboard layout still switches: the password may need another one.
        if self.session.lock.locked() {
            if action == Action::NextKeyboardLayout {
                self.advance_keyboard_layout();
            }

            return;
        }

        match action {
            Action::Terminal | Action::Launcher => {
                if action == Action::Launcher {
                    ux::request(ux::LAUNCHER);
                }

                self.launch_program(action == Action::Terminal);
            }
            Action::Spawn(index) => self.spawn_command(index),
            Action::WorkspaceMode {
                workspace,
                floating,
            } => {
                if self.model.floating_mode(workspace) == floating {
                    return;
                }

                let mut ids = wm_state::IdLookups::default();

                for (id, _) in self.model.workspace_windows(workspace) {
                    if let Some(at) = ids.find(&self.surfaces, id) {
                        let surface = &mut self.surfaces[at];
                        surface.configures.sent = None;
                        surface.window.resize_serial = None;
                        surface.window.prefer_size = false;
                    }
                }

                self.model.set_workspace_mode(workspace, floating);
                self.arrange()
            }
            Action::PanelClock | Action::PanelStatus => self.show_panel(action),
            Action::Screenshot { full } => self.session.programs.request_screenshot(full),
            Action::NextKeyboardLayout => self.next_keyboard_layout(),
            Action::SharePrivate | Action::ShareStop => self.share_action(action),
            Action::Exit => self.session.exit = true,
            Action::ProfileToggle => self.diagnostics.capture.request_toggle(),
            // Kept so existing configs work: same behavior as `profile toggle`.
            Action::ProfileDump => self.diagnostics.capture.request_toggle(),
            Action::IssueReport => (self.arranger.issue_report)(self),
            Action::Close => self.close_toplevel(),
            Action::NextWindow => {
                if let Some(id) = self.model.next_window_id() {
                    self.activate_toplevel(id);
                }
            }
            Action::Focus(d) | Action::Swap(d) => {
                self.model.navigate(d, matches!(action, Action::Swap(_)));

                if let Some(id) = self.model.current()
                    && self.model.floating(id)
                    && let Some(r) = self.model.rect(id)
                {
                    self.dirty.add(r);
                }

                self.arrange()
            }
            Action::CycleLayout { forward } => {
                self.model.cycle_layout(forward);
                self.arrange()
            }
            Action::Float => {
                if let Some(id) = self.model.current() {
                    self.set_floating(id, !self.model.floating(id), None);
                }
            }
            Action::Fullscreen => {
                self.model.toggle();
                self.arrange()
            }
            Action::Workspace(i) => {
                ux::request(ux::WORKSPACE_SWITCH);
                self.switch_workspace(i);
                self.arrange()
            }
            Action::WorkspaceOverview => self.cycle_overview(),
            Action::Send(i) => {
                self.model.send(i);
                self.arrange()
            }
        }
    }
}
