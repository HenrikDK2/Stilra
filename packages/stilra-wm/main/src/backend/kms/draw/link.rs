//! The first commit of a display session on the link that already runs the planned mode.

use super::super::blobs::Blobs;
use super::super::frame_trace;
use super::super::head::Company;
use super::super::plan::Plan;
use crate::state::State;
use crate::trace::Event;
use stilra_sys::event::StallWatchdog;
use stilra_sys_display::drm;
use wm_kms_scanout::reuse::{self, Link};

/// Presents the preserved link when the plan allows it. Asked only for a `modeset`.
pub(super) fn reuse_link(
    (watchdog, company, modeset): (&StallWatchdog, Company, bool),
    (plan, blobs): (&Plan, &Blobs),
    req: &drm::AtomicRequest,
    state: &mut State,
    seq: u64,
) -> Link {
    if !modeset {
        return Link::NeedsModeset;
    }

    watchdog.restart();
    let link = present(plan, blobs, req, (seq, company.queue()));
    watchdog.restart();
    state.trace.push(Event::Number(
        "kms-link-reused",
        u64::from(link == Link::Kept),
    ));
    link
}

/// `queue` is `NONBLOCK` beside other monitors, which must not wait for this one.
fn present(
    plan: &Plan,
    blobs: &Blobs,
    request: &drm::AtomicRequest,
    (sequence, queue): (u64, u32),
) -> Link {
    let route = reuse::Route {
        crtc: plan.crtc,
        connector: plan.connector,
        mode: blobs.mode(),
        hdr: blobs.hdr(),
    };
    let link = reuse::keep(
        &plan.card,
        route,
        request,
        (sequence, queue),
        |test, commit| frame_trace::atomic(sequence, test, commit),
    );

    if link != Link::Busy {
        let modeset = link == Link::NeedsModeset;
        stilra_log::info!("kms", modeset = modeset, "first display commit");
    }

    link
}
