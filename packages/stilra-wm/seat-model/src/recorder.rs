//! Where each side button's press went while a client records a shortcut.

#[derive(Default)]
enum Route {
    #[default]
    Pointer,
    Key,
    ReleasedOnLeave,
}

/// Indexed by side button, from `BTN_SIDE`.
#[derive(Default)]
pub struct Recorder([Route; 2]);

impl Recorder {
    /// Whether the press of `button` was taken from the pointer.
    #[inline]
    pub fn holds(&self, button: usize) -> bool {
        !matches!(self.0[button], Route::Pointer)
    }

    /// Remembers that the press of `button` went to the focused client as a key.
    #[inline]
    pub fn capture(&mut self, button: usize) {
        self.0[button] = Route::Key;
    }

    /// Gives `button` back to the pointer; returns whether its key is still down.
    #[inline]
    pub fn release(&mut self, button: usize) -> bool {
        matches!(std::mem::take(&mut self.0[button]), Route::Key)
    }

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
