//! The walk over everything that holds memory, one gauge per owner.
use crate::gauges::Gauge;
use crate::surfaces;
use stilra_trace::profile;
use wm_commit_pixels::{shm::ShmStateOps as _, shm_restore::ShmRestoreStateOps as _};
use wm_state::State;

/// One owner walk serves legacy trace counters and the bounded direct export.
/// Detail rows overlap the legacy categories and are never added to their totals.
pub fn visit(state: &State, emit: &mut impl FnMut(Gauge)) {
    let process = ("process", 0);
    let (reserved, allocated, occupied) = profile::ring_bytes();
    for (name, basis, bytes) in [
        ("memory:Profiler rings reserved", "capacity_limit", reserved),
        ("memory:Profiler rings resident", "capacity", allocated),
        ("memory:Profiler ring entries", "logical_size", occupied),
    ] {
        emit(Gauge::new(name, basis, process, bytes, (0, 0)));
    }

    let size = (state.w, state.h);
    emit(Gauge::new(
        "memory:Software canvas",
        "resident_page_estimate",
        process,
        state.frame.resident_bytes(),
        size,
    ));
    emit(
        Gauge::new(
            "memory:Software canvas span",
            "logical_size",
            process,
            state.frame.len(),
            size,
        )
        .detail(),
    );
    state
        .capture
        .visit_memory(|name, basis, owner, bytes, size| {
            emit(Gauge::new(name, basis, owner, bytes, size));
        });
    emit(Gauge::new(
        "memory:Toplevel icons",
        "capacity",
        process,
        state.shell.icons.retained_bytes(),
        size,
    ));

    if let Some(renderer) = &state.render.gpu {
        renderer
            .core
            .visit_memory(size, |name, basis, owner, bytes, size, traced| {
                let mut gauge = Gauge::new(name, basis, owner, bytes, size);
                gauge.traced = traced;
                emit(gauge);
            });
    }
    output_buffers(state, size, emit);
    let (mapped, recent) = state.shm.warm.memory_spans();
    for (name, bytes) in [
        ("memory:SHM pool mappings", mapped),
        ("memory:SHM recently read pool mappings", recent),
    ] {
        emit(Gauge::new(name, "mapped_span", process, bytes, (0, 0)).detail());
    }
    emit(Gauge::new(
        "memory:SHM pools kept for idle windows",
        "resident_page_estimate",
        process,
        state.kept_shm_bytes(),
        (0, 0),
    ));
    for surface in &state.surfaces {
        surfaces::visit(surface, emit);
    }
}

/// Whole-output buffers outside the renderer; the painted subset overlaps the mapped size.
fn output_buffers(state: &State, size: (i32, i32), emit: &mut impl FnMut(Gauge)) {
    use std::sync::atomic::Ordering::Relaxed;
    use wm_core_api::pixels::Pixels;
    use wm_scanout_model::dumb_gauge::{DUMB_BYTES, DUMB_PAINTED_BYTES};

    let process = ("process", 0);
    emit(Gauge::new(
        "memory:KMS dumb buffers",
        "mapped_span",
        process,
        DUMB_BYTES.load(Relaxed),
        size,
    ));
    emit(Gauge::new(
        "memory:KMS dumb buffers painted",
        "logical_size",
        process,
        DUMB_PAINTED_BYTES.load(Relaxed),
        size,
    ));
    let hdr = match state
        .render
        .output_color
        .as_ref()
        .map(|color| &color.pixels)
    {
        Some(Pixels::Memory(words)) => words.len() * 4,
        _ => 0,
    };
    emit(Gauge::new(
        "memory:HDR output buffer",
        "logical_size",
        process,
        hdr,
        size,
    ));
    emit(Gauge::new(
        "memory:SHM row-diff scratch",
        "resident_page_estimate",
        process,
        state.row_scratch_bytes(),
        (0, 0),
    ));
    emit(Gauge::new(
        "memory:Pinned pixels awaiting the GPU",
        "mapped_span",
        process,
        stilra_sys::memory::orphaned_pixel_bytes(),
        (0, 0),
    ));
}
