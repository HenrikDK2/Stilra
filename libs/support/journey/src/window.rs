//! Window lookups shared by journey cases.

use crate::Journey;
use stilra_wm_control::Compositor;

impl<C: Compositor> Journey<C> {
    /// Waits until a window with `app_id` is mapped and laid out.
    pub fn until_mapped(&mut self, app_id: &str) {
        self.until(&format!("{app_id} to map"), |journey| {
            journey
                .windows()
                .iter()
                .any(|window| window.app_id.as_deref() == Some(app_id) && window.content.is_some())
        });
    }

    /// Client content rectangle `[x, y, width, height]` of the window with `app_id`.
    pub fn content(&self, app_id: &str) -> [i32; 4] {
        self.window(app_id).content.expect("window content")
    }
}
