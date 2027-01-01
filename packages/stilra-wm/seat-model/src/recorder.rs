//! Where each side button's press went while a client records a shortcut.

#[derive(Default)]
pub enum Route {
    #[default]
    Pointer,
    Key,
    ReleasedOnLeave,
}

#[derive(Default)]
pub struct Recorder(pub [Route; 2]);

impl Recorder {
    pub fn leave(&mut self) {
        // wl_keyboard.leave releases all keys. Swallow the eventual button up,
        // even if focus has returned to the original surface by then.
        for route in &mut self.0 {
            if matches!(route, Route::Key) {
                *route = Route::ReleasedOnLeave;
            }
        }
    }
}
