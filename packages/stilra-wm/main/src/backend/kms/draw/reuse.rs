//! The first commit of every display session (start, greeter handoff, VT resume, HDR
//! replacement) keeps a link that already runs the planned mode. The kernel judges the
//! request without ALLOW_MODESET; only its refusal takes the full modeset path. Never
//! retain blob IDs borrowed from the active scanout in a later modeset request.
use super::frame_trace;
use super::plan::Plan;
use crate::backend::kms::blobs::Blobs;
use std::io;
use stilra_sys_display::drm::{
    AtomicRequest, Properties, {self},
};

#[cfg(feature = "unit-tests")]
pub(in crate::backend::kms) mod fake;
#[cfg(feature = "unit-tests")]
mod tests;

/// The KMS calls the first commit needs, so a recording device can stand in for a card.
pub(in crate::backend::kms) trait Device {
    type Request: Clone;
    fn request(&self) -> Self::Request;
    fn properties(&self, object: u32, kind: u32) -> io::Result<Properties>;
    fn blob(&self, id: u32) -> io::Result<Vec<u8>>;
    fn set(&self, request: &mut Self::Request, object: u32, id: u32, value: u64) -> io::Result<()>;
    fn commit(&self, request: &Self::Request, flags: u32, token: u64) -> io::Result<()>;
}

impl Device for drm::Card {
    type Request = AtomicRequest;

    fn request(&self) -> AtomicRequest {
        self.atomic_request()
    }

    fn properties(&self, object: u32, kind: u32) -> io::Result<Properties> {
        drm::Card::properties(self, object, kind)
    }

    fn blob(&self, id: u32) -> io::Result<Vec<u8>> {
        drm::Card::blob(self, id)
    }

    fn set(&self, request: &mut AtomicRequest, object: u32, id: u32, value: u64) -> io::Result<()> {
        request.set(object, &self.scalar_property(id)?, value)
    }

    fn commit(&self, request: &AtomicRequest, flags: u32, token: u64) -> io::Result<()> {
        request.commit(flags, token)
    }
}

/// The planned route and the blobs this session created for it.
#[derive(Clone, Copy)]
pub(in crate::backend::kms) struct Route {
    pub crtc: u32,
    pub connector: u32,
    pub mode: u32,
    pub hdr: u32,
}

/// What came of a commit on the live link.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::backend::kms) enum Link {
    /// The frame is on its way.
    Kept,
    /// The driver still works on the last change of the display; ask again.
    Busy,
    NeedsModeset,
}

/// `queue` is `NONBLOCK` beside other monitors, which must not wait for this one.
pub(super) fn present(
    plan: &Plan,
    blobs: &Blobs,
    request: &AtomicRequest,
    (sequence, queue): (u64, u32),
) -> Link {
    let route = Route {
        crtc: plan.crtc,
        connector: plan.connector,
        mode: blobs.mode(),
        hdr: blobs.hdr(),
    };
    let link = keep(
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

/// Commits `request` on the live link without a modeset, or reports that it needs one.
/// `commit` is its sequence number and whether it is queued.
pub(in crate::backend::kms) fn keep<D: Device>(
    device: &D,
    route: Route,
    request: &D::Request,
    commit: (u64, u32),
    trace: impl Fn(bool, &mut dyn FnMut() -> io::Result<()>) -> io::Result<()>,
) -> Link {
    let Some(candidate) = candidate(device, route, request) else {
        return Link::NeedsModeset;
    };
    submit(commit, |flags, token| {
        trace(flags == drm::TEST_ONLY, &mut || {
            device.commit(&candidate, flags, token)
        })
    })
}

fn submit(
    (sequence, queue): (u64, u32),
    mut commit: impl FnMut(u32, u64) -> io::Result<()>,
) -> Link {
    if commit(drm::TEST_ONLY, 0).is_err() {
        return Link::NeedsModeset;
    }

    match commit(drm::PAGE_FLIP_EVENT | queue, sequence) {
        Ok(()) => Link::Kept,
        Err(error) if queue != 0 && error.raw_os_error() == Some(frame_trace::EBUSY) => Link::Busy,
        Err(_) => Link::NeedsModeset,
    }
}

/// A different mode always needs a modeset. Byte-identical live blobs replace ours, so
/// unchanged properties stay unchanged; a differing InfoFrame stays a property change.
fn candidate<D: Device>(device: &D, route: Route, request: &D::Request) -> Option<D::Request> {
    let crtc = device.properties(route.crtc, drm::CRTC).ok()?;
    let connector = device.properties(route.connector, drm::CONNECTOR).ok()?;
    if !routed(route.crtc, &crtc, &connector) {
        return None;
    }
    let mode = crtc.get("MODE_ID")?;
    let live = u32::try_from(mode.value).ok()?;
    if !same_timing(&device.blob(live).ok()?, &device.blob(route.mode).ok()?) {
        return None;
    }
    let mut candidate = request.clone();
    device
        .set(&mut candidate, route.crtc, mode.id, mode.value)
        .ok()?;
    if let Some(info) = connector.get(drm::HDR_OUTPUT_METADATA)
        && same_blob(info.value, route.hdr, |id| device.blob(id))
        && info.value != 0
    {
        device
            .set(&mut candidate, route.connector, info.id, info.value)
            .ok()?;
    }
    Some(candidate)
}

fn routed(id: u32, crtc: &Properties, connector: &Properties) -> bool {
    crtc.get("ACTIVE").is_some_and(|p| p.value == 1)
        && crtc.get("MODE_ID").is_some_and(|p| p.value != 0)
        && connector
            .get("CRTC_ID")
            .is_some_and(|p| p.value == u64::from(id))
        && connector.get("link-status").is_none_or(|p| p.value == 0)
}

/// Byte ranges of `struct drm_mode_modeinfo` that `drm_mode_equal` compares: the clock,
/// the ten timing fields and the flags. Name, type and vrefresh never force a modeset.
const TIMING: std::ops::Range<usize> = 0..24;
const FLAGS: std::ops::Range<usize> = 28..32;

fn same_timing(active: &[u8], desired: &[u8]) -> bool {
    active.len() == size_of::<drm::Mode>()
        && desired.len() == active.len()
        && active[TIMING] == desired[TIMING]
        && active[FLAGS] == desired[FLAGS]
}

fn same_blob(active: u64, desired: u32, read: impl Fn(u32) -> io::Result<Vec<u8>>) -> bool {
    if active == 0 || desired == 0 {
        return active == 0 && desired == 0;
    }
    let Ok(active) = u32::try_from(active) else {
        return false;
    };
    matches!((read(active), read(desired)), (Ok(a), Ok(b)) if !a.is_empty() && a == b)
}
