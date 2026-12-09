mod kernel;
mod smaps;

pub(in crate::profile) use kernel::write_process;

use stilra_sys::heap_profile::SamplingAllocator;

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
        state.frame.retained_bytes(),
        0,
        size,
    );
    profile::memory(
        "memory:Software blur backdrops",
        state.backdrop.bytes(),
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

    if let Some(renderer) = &state.gpu {
        renderer.sample_memory(size);
    }

    for surface in &state.surfaces {
        let size = (surface.image_w, surface.image_h);
        let bytes = surface.pixels.retained_bytes();
        profile::memory("memory:Surface pixel copy", bytes, surface.id, size);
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
