//! The dumb buffer of a frame no plane scans out from Vulkan.
use super::super::plan::Result;
use crate::{state::State, trace::Event};

/// Fills `buffers[next]`: Vulkan composes and its mirror is copied in (only the copy
/// runs on the CPU), or a presented client buffer is copied. Returns whether Vulkan
/// composed the frame.
pub(super) fn paint_dumb(
    buffers: &mut [crate::backend::kms::Buffer; 2],
    next: usize,
    cursor: wm_core::layout::Rect,
    state: &mut State,
    software_cursor: bool,
) -> Result<bool> {
    if state.presented.is_none()
        && !crate::gpu::cpu_pinned()
        && let Some(damage) = state.gpu_compose_dumb(software_cursor)
    {
        for &r in &damage {
            for b in buffers.iter_mut() {
                b.damage.add(r);
            }
        }

        let gpu = state.gpu.as_ref().expect("composed on Vulkan");
        let copied = buffers[next].paint_mirror(gpu)?;
        state.trace.push(Event::Number("dumb-copy-px", copied));

        return Ok(true);
    }

    if state.presented.is_some() || state.output_color.is_none() {
        for r in state.dirty.iter() {
            for b in buffers.iter_mut() {
                b.damage.add(r)
            }
        }
    }

    state.compose();

    if let Some(output) = &mut state.output_color
        && let crate::backend::kms::Pixels::Pending(damage) = &mut output.pixels
    {
        for r in damage.iter() {
            for b in buffers.iter_mut() {
                b.damage.add(r);
            }
        }

        damage.clear();
    }

    buffers[next].paint(state, software_cursor.then_some(cursor))?;

    Ok(false)
}
