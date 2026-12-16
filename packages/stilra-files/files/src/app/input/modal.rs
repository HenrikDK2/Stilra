//! Route events left over from button feedback before any background gestures.
use super::App;
use stilra_app::wl::{BUTTON_LEFT, PointerEvent};

impl App {
    pub(super) fn modal_open(&self) -> bool {
        self.ops.modal()
            || self.flash.open()
            || self.picker.as_ref().is_some_and(|picker| picker.modal())
    }

    pub(super) fn modal_pointer(&mut self, event: PointerEvent) -> bool {
        if !self.modal_open() {
            return false;
        }
        // Editable archive names and passwords retain selection and drag.
        if self.ops.overlay() && self.text_pointer(event) {
            return true;
        }
        match event {
            PointerEvent::Scroll { vertical, .. } => {
                self.flash_scroll(vertical);
            }
            PointerEvent::Button {
                pressed: true,
                button: BUTTON_LEFT,
                x,
                y,
            } => {
                let (x, y) = (x as i32, y as i32);
                if !self.flash_click(true, x, y) && !self.operation_click(x, y) {
                    self.picker_click(x, y);
                }
            }
            _ => {}
        }
        true
    }
}
