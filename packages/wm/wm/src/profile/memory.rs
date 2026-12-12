mod kernel;
mod smaps;

pub(in crate::profile) use kernel::{ProcessMaps, write_process};

use stilra_sys_profiling::heap_profile::SamplingAllocator;

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: SamplingAllocator = SamplingAllocator;

use crate::State;
use stilra_trace::profile;
use wayland_server::Resource;

pub(super) fn sample(state: &State) {
    if !profile::enabled() {
        return;
    }

    profile::sample_ring_memory();
    let size = (state.w, state.h);
    profile::memory(
        "memory:Software canvas",
        state.frame.resident_bytes(),
        0,
        size,
    );

    state.capture.sample_memory();
    profile::memory(
        "memory:Toplevel icons",
        state.toplevel_icons.retained_bytes(),
        0,
        size,
    );

    if let Some(renderer) = &state.render.gpu {
        renderer.core.sample_memory(size);
    }

    output_buffers(state, size);

    for surface in &state.surfaces {
        surface_copies(surface);
        crate::profile::storage::backing(surface, crate::profile::storage::Change::Sample);
        let dma = surface
            .dma
            .current
            .as_ref()
            .and_then(|buffer| buffer.data::<crate::handlers::linux_dmabuf::Image>());

        if let Some(image) = dma
            && let Some(mapping) = image.map.as_ref()
        {
            profile::memory(
                "memory:Surface mapped DMA-BUF",
                mapping.mapped_bytes(),
                surface.id,
                (image.width, image.height),
            );
        }

        let shm = surface
            .held
            .as_ref()
            .and_then(|held| held.buffer().data::<crate::handlers::Buffer>());

        if let Some(buffer) = shm {
            profile::memory(
                "memory:Surface held SHM buffer",
                buffer.stride * buffer.h as usize,
                surface.id,
                (buffer.w, buffer.h),
            );
        }
    }

    profile::finish_memory_sample();
}

/// Whole-output buffers outside the renderer: KMS dumb buffers (DRM mappings), the HDR output
/// target (heap `Vec`), and the SHM row-diff scratch (`stilra:pixels`).
fn output_buffers(state: &State, size: (i32, i32)) {
    use crate::backend::kms::{DUMB_BYTES, DUMB_PAINTED_BYTES, Pixels};
    use std::sync::atomic::Ordering::Relaxed;

    profile::memory("memory:KMS dumb buffers", DUMB_BYTES.load(Relaxed), 0, size);
    // The part of the line above that was ever written; the rest only stands by.
    let painted = DUMB_PAINTED_BYTES.load(Relaxed);
    profile::memory("memory:KMS dumb buffers painted", painted, 0, size);

    let hdr = match state
        .render
        .output_color
        .as_ref()
        .map(|color| &color.pixels)
    {
        Some(Pixels::Memory(words)) => words.len() * 4,
        _ => 0,
    };

    profile::memory("memory:HDR output buffer", hdr, 0, size);
    let scratch = state.row_scratch_bytes();
    profile::memory("memory:SHM row-diff scratch", scratch, 0, (0, 0));
    // Surface pixels a replaced or closed surface left to an upload still reading them.
    let pinned = stilra_sys::memory::orphaned_pixel_bytes();
    profile::memory("memory:Pinned pixels awaiting the GPU", pinned, 0, (0, 0));
}

/// Per-surface CPU images, each a `stilra:pixels` mapping except the readback host buffer.
fn surface_copies(surface: &crate::state::Surface) {
    let size = (surface.image_w, surface.image_h);
    let bytes = surface.pixels.resident_bytes();

    // Sampled dmabufs keep `pixels` sized for software readers (`dmabuf.rs::stale_pixels`).
    let name = if surface.dma.current.is_some() {
        "memory:Surface DMA-BUF fallback image"
    } else {
        "memory:Surface pixel copy"
    };
    profile::memory(name, bytes, surface.id, size);

    if let Some(parked) = &surface.scaling.other {
        let size = (parked.width, parked.height);
        let bytes = parked.pixels.resident_bytes();
        profile::memory(
            "memory:Surface parked unscaled pixels",
            bytes,
            surface.id,
            size,
        );
    }

    if let Some(copy) = surface
        .scaling
        .gpu_pixels
        .as_ref()
        .and_then(|cell| cell.get())
    {
        let bytes = copy.resident_bytes();
        profile::memory("memory:Surface CPU reader copy", bytes, surface.id, size);
    }

    let spare = surface.dma.spare_bytes();

    if spare != 0 {
        profile::memory("memory:DMA-BUF readback spare", spare, surface.id, size);
    }
}
