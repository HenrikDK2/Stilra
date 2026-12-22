//! State-level helpers for the direct-capture policy.

use super::{Grant, Origin, Verdict};
use crate::{
    capture::{CaptureEvent, Source, StopReason},
    state::State,
    trace::Event,
};
use wayland_server::Client;

impl State {
    /// What a direct client's new pixel capture session needs.
    pub(crate) fn admit(&self, client: &Client) -> Verdict {
        self.admit_for(client, Grant::Capture)
    }

    /// What a direct client's request for `grant` needs. Asking needs a portal that can show the dialog.
    pub(crate) fn admit_for(&self, client: &Client, grant: Grant) -> Verdict {
        match self
            .consent
            .policy
            .verdict(client.get_data::<Origin>(), grant)
        {
            Verdict::Ask if self.ready_bind().is_none() => Verdict::Deny,
            verdict => verdict,
        }
    }

    /// Title of the toplevel a source names; `None` for the output or a window gone already.
    pub(crate) fn source_title(&self, source: Option<&Source>) -> Option<String> {
        let Some(Source::Toplevel {
            surface,
            generation,
        }) = source
        else {
            return None;
        };

        self.surfaces
            .iter()
            .find(|s| s.id == *surface && s.map_generation == *generation)
            .map(|s| s.window.title.clone())
    }

    /// Trace a direct session refused at creation; it never gets a capture session.
    pub(crate) fn refuse_direct(&mut self) {
        let id = self.capture.allocate_id();
        let reason = StopReason::Denied;

        self.trace
            .push(Event::Capture(CaptureEvent::Stop { id, reason }));
    }
}
