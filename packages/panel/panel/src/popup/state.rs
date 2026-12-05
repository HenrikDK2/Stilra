//! Content state of a popup that changes without a new surface: scale, pages, status text.

use super::*;

impl Popup {
    /// The surface scale changed: drop the buffer and repaint at the new size.
    pub fn rescale(&mut self) {
        self.slot = None;
        self.pixels.clear();
        self.dirty = true;
    }

    pub fn page(&mut self, forward: bool) {
        if self.detail != Detail::Status(Control::Media) {
            return;
        }

        if forward && let Some(offset) = self.next_page.take() {
            self.pages.push(offset);
            self.dirty = true;
        } else if !forward && self.pages.len() > 1 {
            self.pages.pop();
            self.dirty = true;
        }
    }

    pub fn update_status(&mut self, services: &crate::services::Services) {
        if let Detail::Status(control) = self.detail {
            let (_, description) = control.description(services);

            if self.description != description {
                self.description.clear();
                self.description.push_str(description);
                self.pages.truncate(1);
                self.dirty = true;
            }
        }
    }
}
