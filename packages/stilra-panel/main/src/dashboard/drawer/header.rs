use super::Header;
impl crate::Screen {
    pub fn drawer_battery(&self) -> Option<panel_system::battery::Battery> {
        match self.drawer {
            Some(
                super::View::Dashboard
                | super::View::Section(crate::dashboard::popup::Control::Battery),
            ) => self.battery,
            _ => None,
        }
    }

    pub fn drawer_actions(&self) -> Header {
        if self.drawer == Some(super::View::Dashboard) {
            self.session_actions
        } else {
            Header::default()
        }
    }

    pub fn resource_usage(&self) -> Option<stilra_os::usage::Usage> {
        (self.drawer == Some(super::View::Dashboard)).then_some(self.usage)
    }

    pub fn set_resource_usage(&mut self, usage: stilra_os::usage::Usage) {
        if self.usage == usage {
            return;
        }

        self.usage = usage;

        if self.drawer == Some(super::View::Dashboard)
            && let Some(rail) = &self.rail
        {
            self.dirty[rail.widgets.len() + 2] = true;
        }
    }

    pub fn set_session_actions(&mut self, actions: Header) {
        if self.session_actions == actions {
            return;
        }

        self.session_actions = actions;

        if self.drawer == Some(super::View::Dashboard) {
            if let Some(full) = self.dirty.first_mut() {
                *full = true;
            }

            self.drawer_input.hit = None;
            self.drawer_input.pointer = Default::default();
            self.drawer_input.focus.set(None);
        }
    }

    /// Keep the default focus on the controls and include the header in keyboard navigation.
    pub fn drawer_step(&self, from: Option<usize>, forward: bool) -> Option<usize> {
        let tiles = self.drawer_tiles();
        let slots = || tiles.slots().chain(self.drawer_actions().slots());

        match from {
            Some(at) if forward => slots().find(|&slot| slot > at).or_else(|| slots().next()),
            Some(at) => slots()
                .take_while(|&slot| slot < at)
                .last()
                .or_else(|| slots().last()),
            None if forward => slots().next(),
            None => slots().last(),
        }
    }
}
