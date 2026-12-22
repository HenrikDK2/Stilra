use crate::{notice::Notice, overlay::Banner};
use std::io;

/// What the compositor itself draws over the windows.
pub(crate) struct Overlays {
    pub(crate) notice: Notice,
    pub(crate) banner: Option<Banner>,
    pub(crate) bell: crate::handlers::system_bell::Flash,
}

impl Overlays {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            notice: Notice::new()?,
            banner: None,
            bell: Default::default(),
        })
    }
}
