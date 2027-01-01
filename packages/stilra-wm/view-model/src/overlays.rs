//! What the compositor itself draws over the windows. No `State`.

use crate::{bell_flash::Flash, notice::Notice, overlay::Banner};
use std::io;

/// What the compositor itself draws over the windows.
pub struct Overlays {
    pub notice: Notice,
    pub banner: Option<Banner>,
    pub bell: Flash,
}

impl Overlays {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            notice: Notice::new()?,
            banner: None,
            bell: Default::default(),
        })
    }
}
