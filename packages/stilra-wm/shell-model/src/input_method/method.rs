//! What the input method asked for, until its `commit`.

use wayland_protocols_misc::zwp_input_method_v2::server::zwp_input_method_v2 as method_object;

/// What the input method asked for since its last `commit`.
#[derive(Default)]
pub struct Pending {
    pub commit: String,
    pub preedit: String,
    pub preedit_cursor: (i32, i32),
    /// Bytes to delete before and after the cursor.
    pub delete: (u32, u32),
}

impl Pending {
    pub fn clear(&mut self) {
        self.commit.clear();
        self.preedit.clear();
        self.preedit_cursor = (0, 0);
        self.delete = (0, 0);
    }
}

pub struct Method {
    pub object: method_object::ZwpInputMethodV2,
    /// `done` events sent: the serial the input method echoes in `commit`.
    pub done: u32,
    pub pending: Pending,
}

impl Method {
    pub fn new(object: method_object::ZwpInputMethodV2) -> Self {
        Self {
            object,
            done: 0,
            pending: Pending::default(),
        }
    }

    pub fn send_done(&mut self) {
        self.done = self.done.wrapping_add(1);
        self.object.done();
    }

    /// The text field changed or lost the input method: start the next round clean.
    pub fn reset(&mut self) {
        self.pending.clear();
    }
}
