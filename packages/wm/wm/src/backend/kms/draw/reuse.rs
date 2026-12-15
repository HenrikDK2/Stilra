//! Reuse an already matching link on the first desktop frame. Never retain
//! blob IDs borrowed from the active scanout in a later modeset request.
use super::{frame_trace, plan::Plan};
use crate::backend::kms::blobs::Blobs;
use std::io;
use stilra_sys_display::drm::{self, AtomicRequest, Properties};

#[cfg(test)]
mod tests;

pub(super) fn present(
    plan: &Plan,
    blobs: &Blobs,
    request: &AtomicRequest,
    vrr: bool,
    sequence: u64,
) -> bool {
    let Some(candidate) = candidate(plan, blobs, request, vrr) else {
        return false;
    };
    submit(sequence, |flags, token| {
        frame_trace::atomic(sequence, flags == drm::TEST_ONLY, || {
            candidate.commit(flags, token)
        })
    })
}

fn submit(sequence: u64, mut commit: impl FnMut(u32, u64) -> io::Result<()>) -> bool {
    commit(drm::TEST_ONLY, 0).is_ok() && commit(drm::PAGE_FLIP_EVENT, sequence).is_ok()
}

fn candidate(
    plan: &Plan,
    blobs: &Blobs,
    request: &AtomicRequest,
    vrr: bool,
) -> Option<AtomicRequest> {
    let card = &plan.card;
    let crtc = card.properties(plan.crtc, drm::CRTC).ok()?;
    let connector = card.properties(plan.connector, drm::CONNECTOR).ok()?;
    if !matches_link(plan.crtc, &crtc, &connector, &plan.color.settings, vrr) {
        return None;
    }

    // Keep every plane, cursor and color assignment. Substitute only byte-
    // identical blobs, still referenced by the active CRTC and connector.
    let mut candidate = request.clone();
    for (object, properties, key, desired) in [
        (plan.crtc, &crtc, "MODE_ID", blobs.mode()),
        (
            plan.connector,
            &connector,
            drm::HDR_OUTPUT_METADATA,
            blobs.hdr(),
        ),
    ] {
        let current = properties.get(key).map_or(0, |p| p.value);
        if !same_blob(current, desired, |id| card.blob(id)) {
            return None;
        }
        if current != 0 {
            let property = card.scalar_property(properties.get(key)?.id).ok()?;
            candidate.set(object, &property, current).ok()?;
        }
    }
    Some(candidate)
}

fn matches_link(
    id: u32,
    crtc: &Properties,
    connector: &Properties,
    settings: &[super::plan::hdr::Setting],
    vrr: bool,
) -> bool {
    crtc.get("ACTIVE").is_some_and(|p| p.value == 1)
        && crtc.get("MODE_ID").is_some_and(|p| p.value != 0)
        && crtc.get(drm::VRR_ENABLED).map_or(0, |p| p.value) == u64::from(vrr)
        && connector
            .get("CRTC_ID")
            .is_some_and(|p| p.value == u64::from(id))
        && connector.get("link-status").is_none_or(|p| p.value == 0)
        && settings.iter().all(|setting| {
            connector.get(setting.key).is_some_and(|p| {
                p.id == setting.id
                    && (setting.key == drm::HDR_OUTPUT_METADATA || p.value == setting.value)
            })
        })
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
