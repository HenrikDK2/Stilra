//! The checks made before a first frame: the HDR modeset and the cursor plane.

use super::*;

pub(super) enum HdrProbe {
    Accepted,
    Woke,
    Rejected(String),
}

/// Asks the driver about the HDR modeset first: a refusal picks SDR before any
/// frame of the failed configuration is committed.
pub(super) fn hdr_test_only(
    power: &mut Power,
    plan: &Plan,
    state: &mut State,
    req: &drm::AtomicRequest,
) -> HdrProbe {
    if plan.color.hdr.is_none() || state.render.output_color.is_none() {
        return HdrProbe::Accepted;
    }

    match req.commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0) {
        Ok(()) => HdrProbe::Accepted,
        Err(e) if super::super::power::wake_refused(power, plan, state, &e) => HdrProbe::Woke,
        Err(e) => HdrProbe::Rejected(format!("TEST_ONLY check rejected ({e})")),
    }
}

/// The dumb frame painted again once the cursor is in software.
pub(super) struct Repaint<'a> {
    pub(super) buffers: &'a mut [Buffer; 2],
    pub(super) next: usize,
    pub(super) cursor: Rect,
    pub(super) plan: &'a Plan,
}

/// The driver refused the cursor plane: both requests detach it and the frame
/// is painted again with the cursor in software.
pub(super) fn software_cursor(
    plane: &CursorPlane,
    requests: [&mut drm::AtomicRequest; 2],
    state: &mut State,
    repaint: Repaint<'_>,
) -> Result<()> {
    let Repaint {
        buffers,
        next,
        cursor,
        plan,
    } = repaint;

    detach_cursor_plane(plane, requests)?;
    state.direct.shm_path = PresentPath::Compose;
    state.prepare_present();
    state.dirty.add(state.drawn_area());
    buffers[next].damage.fill();
    paint_dumb(
        buffers,
        next,
        cursor,
        state,
        (plan, true, &mut Clips::default()),
    )?;

    Ok(())
}
