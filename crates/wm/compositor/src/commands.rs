use crate::state::State;
use wm_core::action::Action;
impl State {
    pub fn execute(&mut self, action: Action) {
        match action {
            Action::Terminal | Action::Launcher => {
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

                for (id, _) in self.model.workspace_windows(workspace) {
                    if let Some(surface) = self.surfaces.iter_mut().find(|surface| surface.id == id)
                    {
                        surface.configured = None;
                        surface.resize_serial = None;
                        surface.prefer_size = false;
                    }
                }

                self.model.set_workspace_mode(workspace, floating);
                self.arrange()
            }
            Action::PanelClock | Action::PanelStatus => self.panel.show(action),
            Action::ShareSwitch
            | Action::SharePrivate
            | Action::ShareStop
            | Action::Screenshot => self.share_action(action),
            Action::Exit => self.exit = true,
            Action::Close => {
                if let Some(s) = self
                    .surfaces
                    .iter()
                    .find(|s| Some(&s.obj) == self.focused.as_ref())
                {
                    if let Some(id) = s.xwindow {
                        self.xclose.push(id);
                    } else if let Some(layer) = &s.layer {
                        layer.closed()
                    } else if let Some(top) = &s.top {
                        top.close()
                    }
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
                self.model.switch(i);
                self.arrange()
            }
            Action::Send(i) => {
                self.model.send(i);
                self.arrange()
            }
        }
    }
}
