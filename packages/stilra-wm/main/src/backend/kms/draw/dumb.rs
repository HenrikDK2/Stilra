//! The dumb buffer of a frame no plane scans out from Vulkan.
use crate::render::gpu::dumb::GpuDumbState;
use crate::{
    render::{entry::EntryState as _, views::frame::ViewsFrameState as _},
    state::State,
    trace::Event,
};
use wm_compose::mirror_paint::BufferPaint;
use wm_kms::plan::{Plan, Result};

/// The driver has no memory for a buffer now. Nothing was composed.
#[derive(Debug)]
pub(super) struct NoBuffer(Box<dyn std::error::Error>);

impl std::fmt::Display for NoBuffer {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "no display buffer: {}", self.0)
    }
}

impl std::error::Error for NoBuffer {}

/// The buffers a dumb frame is painted into, and what places the cursor on it.
pub(super) struct Repaint<'a> {
    pub(super) buffers: &'a mut [wm_compose::mirror_paint::Buffer; 2],
    pub(super) next: usize,
    pub(super) cursor: wm_core::layout::Rect,
    pub(super) plan: &'a Plan,
}

/// Fills `buffers[next]`: Vulkan composes and its mirror is copied in (only the copy
/// runs on the CPU), or a presented client buffer is copied. Returns whether Vulkan
/// composed the frame. Fails without a renderer.
pub(super) fn paint_dumb(
    repaint: Repaint<'_>,
    state: &mut State,
    software_cursor: bool,
    clips: &mut wm_scanout_model::damage_clips::Clips,
) -> Result<bool> {
    let Repaint {
        buffers,
        next,
        cursor,
        plan,
    } = repaint;

    // A released buffer comes back, damaged whole, before its first paint.
    buffers[next].ensure(plan).map_err(NoBuffer)?;

    if state.direct.presented.is_none() {
        let Some(damage) = state.gpu_compose_dumb(software_cursor) else {
            return Err("no renderer to compose the dumb buffer".into());
        };

        let damage: Vec<_> = damage.iter().map(|rect| state.on_monitor(*rect)).collect();
        clips.record(
            wm_scanout_model::damage_clips::ClipSource::Dumb,
            damage.iter().copied(),
        );

        for &r in &damage {
            for b in buffers.iter_mut() {
                b.damage.add(r);
            }
        }

        let gpu = state.render.gpu.as_ref().expect("composed on Vulkan");
        let overlays = software_cursor || !state.capture.indicator.strips.is_empty();
        let copied = buffers[next].paint_mirror(gpu, overlays)?;
        state.trace.push(Event::Number("dumb-copy-px", copied));

        return Ok(true);
    }

    clips.record(
        wm_scanout_model::damage_clips::ClipSource::Dumb,
        state.dirty.iter().map(|rect| state.on_monitor(rect)),
    );

    for r in state.dirty.iter().map(|rect| state.on_monitor(rect)) {
        for b in buffers.iter_mut() {
            b.damage.add(r)
        }
    }

    state.compose();
    buffers[next].paint(state, software_cursor.then_some(cursor))?;

    Ok(false)
}
