//! Dock press tracking, focus updates, and slot predicates on [`Rail`].

use super::{Kind, Rail, status};

impl Rail {
    #[inline]
    pub fn cancel_dock_press(&mut self) {
        self.pressed_window = None;
    }

    pub fn track_dock_press(
        &mut self,
        event: stilra_wlclient::PointerEvent,
        desktop: &panel_session::Desktop,
    ) -> Option<u64> {
        use stilra_wlclient::{BUTTON_LEFT, PointerEvent};
        match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            } => {
                self.pressed_window = self
                    .hit(x.floor() as i32, y.floor() as i32)
                    .and_then(|index| self.app_at(index))
                    .and_then(|app| desktop.active_sequence_for(&app.ids));
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: false,
                ..
            } => return self.pressed_window.take(),
            PointerEvent::Leave => self.cancel_dock_press(),
            _ => {}
        }
        None
    }

    pub fn update_focus(&mut self, desktop: &panel_session::Desktop, dirty: &mut [bool]) {
        let start = self.dock_start();
        for (index, app) in self.plan.apps.iter().enumerate() {
            let slot = start + index;
            if let Kind::Dock(windows) = &mut self.widgets[slot].kind {
                let focused = desktop.has_active_window(&app.ids);
                dirty[slot + 1] |= windows.focused != focused;
                windows.focused = focused;
            }
        }
    }

    /// Whether widget `index` is an app tile that can open a menu.
    #[inline]
    pub fn is_app_tile(&self, index: usize) -> bool {
        self.widgets
            .get(index)
            .is_some_and(|widget| matches!(widget.kind, Kind::Dock(_)))
    }

    #[inline]
    pub fn is_clock(&self, index: usize) -> bool {
        self.widgets
            .get(index)
            .is_some_and(|widget| widget.kind == Kind::Clock)
    }

    #[inline]
    pub fn zerotier_index(&self) -> usize {
        self.widgets.len() - 1 - status::SLOTS
    }
}
