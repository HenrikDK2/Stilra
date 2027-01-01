//! The direct-capture policy (`wm_capture::policy`) asked with what `State` knows.

use crate::capture::share::ShareConfig as _;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture::policy::Policy;
pub(crate) use wm_capture::policy::{Grant, List, Origin, Sandbox, Verdict, offers_list};

use crate::{
    capture::{CaptureEvent, Source, StopReason},
    state::State,
    trace::Event,
};
use wayland_server::Client;

/// Shared authorization for privileged seat protocols.
pub(crate) mod access {
    use wayland_server::Resource;
    pub(crate) use wm_capture::policy::access::*;

    pub(crate) fn can_inject(state: &super::State, object: &impl Resource) -> bool {
        !state.session.greeter
            && !state.session.lock.locked()
            && object.client().as_ref().is_some_and(virtual_input)
    }
}

pub(crate) trait CapturePolicy {
    /// What a direct client's new pixel capture session needs.
    fn admit(&self, client: &Client) -> Verdict;

    /// What a direct client's request for `grant` needs. Asking needs a portal that can show the dialog.
    fn admit_for(&self, client: &Client, grant: Grant) -> Verdict;

    /// Title of the toplevel a source names; `None` for the output or a window gone already.
    fn source_title(&self, source: Option<&Source>) -> Option<String>;

    /// Trace a direct session refused at creation; it never gets a capture session.
    fn refuse_direct(&mut self);
}

impl CapturePolicy for State {
    fn admit(&self, client: &Client) -> Verdict {
        self.admit_for(client, Grant::Capture)
    }

    fn admit_for(&self, client: &Client, grant: Grant) -> Verdict {
        match self
            .consent
            .policy
            .verdict(client.get_data::<Origin>(), grant)
        {
            Verdict::Ask if self.ready_bind().is_none() => Verdict::Deny,
            verdict => verdict,
        }
    }

    fn source_title(&self, source: Option<&Source>) -> Option<String> {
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

    fn refuse_direct(&mut self) {
        let id = self.capture.allocate_id();
        let reason = StopReason::Denied;

        self.trace
            .push(Event::Capture(CaptureEvent::Stop { id, reason }));
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
