//! Turning CRTCs off: that of an unplugged monitor, and those the console left running for
//! monitors that stay dark. Until then no other monitor can have their hardware.

use std::io;
use stilra_sys_display::drm::{self, AtomicRequest, Card, Properties};

/// The CRTCs of `card` that run without being one of `kept`.
pub fn strays(card: &Card, kept: &[u32]) -> io::Result<Vec<u32>> {
    let mut others = card.resources()?.crtcs;
    // perf-ok: small fixed list (a card has at most 32 CRTCs)
    others.retain(|id| !kept.contains(id));
    let mut strays = Vec::new();

    for id in others {
        if card.crtc(id)?.mode_valid != 0 {
            strays.push(id);
        }
    }

    Ok(strays)
}

/// Turns `crtcs` off and frees their connectors and planes. `flags` must include
/// `ALLOW_MODESET`.
pub fn commit(card: &Card, crtcs: &[u32], flags: u32) -> io::Result<()> {
    let _stall = stilra_log::StallGuard::start("kms", "outputs-off", 100);

    request(card, crtcs)?.commit(flags, 0)
}

fn request(card: &Card, crtcs: &[u32]) -> io::Result<AtomicRequest> {
    let mut request = card.atomic_request();
    let mut clear = |object: u32, properties: &Properties, key: &str| {
        let Some(property) = properties.get(key) else {
            return Ok(());
        };

        request.set(object, &card.scalar_property(property.id)?, 0)
    };
    let shown = |properties: &Properties| {
        properties
            .get("CRTC_ID")
            .is_some_and(|property| crtcs.iter().any(|crtc| property.value == u64::from(*crtc)))
    };

    for &crtc in crtcs {
        let properties = card.properties(crtc, drm::CRTC)?;
        clear(crtc, &properties, "ACTIVE")?;
        clear(crtc, &properties, "MODE_ID")?;
    }

    for id in card.resources()?.connectors {
        let properties = match card.properties(id, drm::CONNECTOR) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            properties => properties?,
        };

        if shown(&properties) {
            clear(id, &properties, "CRTC_ID")?;
        }
    }

    for id in card.plane_ids()? {
        let properties = card.properties(id, drm::PLANE)?;

        if shown(&properties) {
            clear(id, &properties, "FB_ID")?;
            clear(id, &properties, "CRTC_ID")?;
        }
    }

    Ok(request)
}
