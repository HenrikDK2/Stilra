use crate::state::State;
use stilra_protocols::server::panel::wm_panel_v1::WmPanelV1;
use wayland_server::Resource;

pub(crate) trait PanelKeyboardState {
    fn send_keyboard_layout(&self, obj: &WmPanelV1);

    fn broadcast_keyboard_layout(&self);
}

impl PanelKeyboardState for State {
    fn send_keyboard_layout(&self, obj: &WmPanelV1) {
        if obj.version() < 4 {
            return;
        }

        let (index, name) = self
            .seat
            .keyboard_layouts
            .as_ref()
            .map_or((0, None), |layout| {
                let (index, name) = layout.indicator();

                (index, Some(name.to_owned()))
            });

        if obj.version() >= 5 {
            let switchable = self
                .seat
                .keyboard_layouts
                .as_ref()
                .is_some_and(|layout| layout.switchable());
            obj.keyboard_layout_switchable(u32::from(switchable));
        }

        obj.keyboard_layout(index, name);
    }

    fn broadcast_keyboard_layout(&self) {
        for obj in &self.panel.clients {
            self.send_keyboard_layout(obj);
        }
    }
}
