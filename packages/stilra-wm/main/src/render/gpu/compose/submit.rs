//! Recording and submitting the composed frame.

use super::*;
use crate::render::gpu::hdr_submit;

pub(super) struct SubmitFrame<'a> {
    pub(super) hdr_params: Option<HdrSceneParams>,
    pub(super) backdrops: &'a effects::Backdrops,
    pub(super) overview: &'a overview::Frame,
    pub(super) probe: Probe,
    pub(super) job: u64,
}

pub(super) fn record_and_submit(
    state: &State,
    uploads: Uploads<'_>,
    frame: SubmitFrame<'_>,
) -> Result<OwnedFd> {
    let SubmitFrame {
        hdr_params,
        backdrops,
        overview,
        probe,
        job,
    } = frame;
    if let Some(params) = hdr_params {
        let mut paint = uploads.hdr_scene(params)?;
        let record = stilra_trace::profile::span!("record");
        overview.paint(state, &mut paint, backdrops)?;
        probe.backdrop(&mut paint, scene::area(state.drawn_area()))?;
        drop(record);
        lost::check(lost::Point::Submit)?;
        probe.before_submit(job);

        let _submit =
            stilra_trace::profile::span!("submit", [state.clock.seq.wrapping_add(1), 0, 0, 0]);
        return hdr_scene::submit(state, paint);
    }

    if let Some(output) = state
        .render
        .sdr_output
        .as_ref()
        .filter(|_| !state.mixed_hdr())
    {
        let damage = state
            .dirty
            .iter()
            .map(|r| r.clip(state.drawn_area()))
            .filter(|r| scene::visible(*r))
            .map(scene::area);
        let _submit =
            stilra_trace::profile::span!("submit", [state.clock.seq.wrapping_add(1), 0, 0, 0]);
        return uploads.tuned_output(
            (color::SDR_LUT, &hdr::shader(&output.transform, true)),
            damage,
            |paint| {
                let _record = stilra_trace::profile::span!("record");
                overview.paint(state, paint, backdrops)?;
                probe.backdrop(paint, scene::area(state.drawn_area()))?;
                probe.before_submit(job);
                lost::check(lost::Point::Submit)
            },
            &super::super::display::sdr_shade(state),
            scene::indicator(state, false),
        );
    }

    // Beside an HDR output, SDR tuning reads the untuned scene image after the light pass.
    let mut paint = if state.render.sdr_output.is_some() {
        uploads.scene()?
    } else {
        uploads.paint()?
    };
    let record = stilra_trace::profile::span!("record");
    overview.paint(state, &mut paint, backdrops)?;
    probe.backdrop(&mut paint, scene::area(state.drawn_area()))?;
    drop(record);
    lost::check(lost::Point::Submit)?;
    probe.before_submit(job);

    let _submit =
        stilra_trace::profile::span!("submit", [state.clock.seq.wrapping_add(1), 0, 0, 0]);

    hdr_submit::submit(state, paint)
}
