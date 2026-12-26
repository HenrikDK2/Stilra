//! Route Wayland frame callbacks to the shared sign-in prompt.

use super::{App, OutputId};
use stilra_wlclient::wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_callback};

struct Cleared(OutputId);

impl App {
    pub(crate) fn check_handoff(&mut self) {
        self.sign_in.check_removed(&mut self.screens);
    }

    pub(super) fn content_to_draw(&mut self) -> Option<OutputId> {
        self.sign_in.content(&self.screens, |id| {
            self.screens
                .surface(id)
                .expect("present surface")
                .frame(&self.queue, Cleared(id));
        })
    }
}

impl Dispatch<wl_callback::WlCallback, Cleared> for App {
    fn event(
        app: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        cleared: &Cleared,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if app.sign_in.cleared(cleared.0) {
            app.screens.invalidate_content();
        }
    }
}
