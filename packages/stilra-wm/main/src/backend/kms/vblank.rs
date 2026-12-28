//! Callback cookies survive an in-place output replacement on the same DRM file.
use super::timing;
use crate::State;
use std::io;
use stilra_sys_display::drm::FlipEvent;

#[cfg(feature = "unit-tests")]
mod tests;

pub(super) struct Vblank {
    next: Option<u64>,
    callback: Option<u64>,
}

impl Default for Vblank {
    fn default() -> Self {
        Self {
            next: Some(u64::MAX),
            callback: None,
        }
    }
}

impl Vblank {
    pub(super) fn request(
        &mut self,
        submit: impl FnOnce(u64) -> io::Result<()>,
    ) -> io::Result<Option<u64>> {
        let Some(cookie) = self.next else {
            return Ok(None);
        };

        match submit(cookie) {
            Ok(()) => {
                self.next = Some(cookie.wrapping_sub(1));
                Ok(Some(cookie))
            }
            Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                self.next = None;
                stilra_log::info!("kms", "using page flips for callbacks without damage");
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(super) fn track(&mut self, cookie: u64, state: &mut State, hidden: Option<Vec<u32>>) {
        self.callback = Some(cookie);
        timing::submit_callback_vblank(state, hidden);
    }

    pub(super) fn pending(&self) -> bool {
        self.callback.is_some()
    }

    pub(super) fn complete(&mut self, event: &FlipEvent) -> bool {
        if event.page_flip || self.callback != Some(event.user_data) {
            return false;
        }
        self.callback = None;
        true
    }

    pub(super) fn cancel(&mut self, state: &mut State) {
        if self.callback.take().is_some() {
            timing::cancel_callback_vblank(state);
        }
    }
}
