//! Route events left over from button feedback before any background gestures.
use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
use files_app_state::{App, Host};
use stilra_app::wl::{BUTTON_LEFT, PointerEvent};

use crate::picker::input::PickerInputImpl;

pub trait ModalInputImpl {
    fn modal_pointer(&mut self, event: PointerEvent) -> bool;
}

impl<D: Host> ModalInputImpl for App<D> {
    fn modal_pointer(&mut self, event: PointerEvent) -> bool {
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
