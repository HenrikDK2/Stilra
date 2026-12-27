//! Renderer memory gauges for the profiler.

use crate::Renderer;

impl<C: stilra_sys_vulkan_api::vk::RenderCanvas> Renderer<C> {
    pub fn sample_memory(&self, size: (i32, i32)) {
        self.visit_memory(size, |name, _, (_, id), bytes, size, traced| {
            if traced {
                stilra_trace::profile::memory(name, bytes, id, size);
            }
        });
    }

    /// Read owner gauges without touching trace storage or changing resource lifetimes.
    /// The final flag preserves the legacy trace gauge set; detail rows overlap it.
    pub fn visit_memory(
        &self,
        size: (i32, i32),
        mut memory: impl FnMut(&'static str, &'static str, (&'static str, u32), usize, (i32, i32), bool),
    ) {
        let bytes = self.canvas.memory();

        canvas_gauges(&bytes, size, &mut memory);
        allocation_details(&bytes, size, &mut memory);
        for (id, (width, height), bytes) in self.canvas.effect_cache_memory() {
            memory(
                "memory:Vulkan cached effect allocation",
                "vulkan_allocation",
                ("effect_cache", id),
                bytes,
                (width as i32, height as i32),
                false,
            );
        }

        for texture in self.canvas.texture_memory() {
            let (width, height) = texture.size;
            let size = (width as i32, height as i32);
            memory(
                "memory:Surface Vulkan texture",
                "vulkan_allocation",
                ("surface", texture.id),
                texture.bytes,
                size,
                true,
            );
        }

        let tagged = C::tagged_memory();
        let total: usize = tagged.iter().map(|entry| entry.1).sum();
        for (category, bytes) in tagged {
            memory(
                tagged_name(category),
                "vulkan_allocation",
                ("tagged", category as u32),
                bytes,
                (0, 0),
                true,
            );
        }

        // The largest heap is VRAM on discrete and integrated GPUs; its remainder is driver or untagged.
        let heaps: Vec<_> = self.canvas.heap_memory().collect();
        if let Some(top) = heaps.iter().max_by_key(|heap| heap.usage) {
            memory(
                "memory:Vulkan driver/untagged",
                "driver_estimate",
                ("tagged", u32::MAX),
                (top.usage as usize).saturating_sub(total),
                (0, 0),
                true,
            );
        }

        for heap in heaps {
            memory(
                "memory:Vulkan heap usage",
                "driver_estimate",
                ("vulkan_heap", heap.index),
                heap.usage as usize,
                (0, 0),
                true,
            );
            memory(
                "memory:Vulkan heap budget",
                "driver_estimate",
                ("vulkan_heap", heap.index),
                heap.budget as usize,
                (0, 0),
                true,
            );
        }
    }
}

type MemoryVisitor<'a> =
    dyn FnMut(&'static str, &'static str, (&'static str, u32), usize, (i32, i32), bool) + 'a;

fn canvas_gauges(
    bytes: &stilra_sys_vulkan_api::vk::CanvasMemory,
    size: (i32, i32),
    memory: &mut MemoryVisitor<'_>,
) {
    for (name, basis, value) in [
        ("memory:Vulkan canvas", "vulkan_allocation", bytes.canvas),
        (
            "memory:Vulkan swapchain",
            "vulkan_allocation",
            bytes.swapchain,
        ),
        (
            "memory:Vulkan blur backdrop targets",
            "logical_size",
            bytes.backdrops,
        ),
        (
            "memory:Vulkan color targets",
            "logical_size",
            bytes.output_stage,
        ),
        ("memory:Vulkan upload staging", "capacity", bytes.uploads),
        ("memory:Vulkan capture staging", "capacity", bytes.capture),
        (
            "memory:Vulkan retired textures",
            "vulkan_allocation",
            bytes.retired_textures,
        ),
    ] {
        memory(name, basis, ("process", 0), value, size, true);
    }
}

fn allocation_details(
    bytes: &stilra_sys_vulkan_api::vk::CanvasMemory,
    size: (i32, i32),
    memory: &mut MemoryVisitor<'_>,
) {
    for (name, value) in [
        (
            "memory:Vulkan pooled effect allocations",
            bytes.effect_allocations[0],
        ),
        (
            "memory:Vulkan cached effect allocations",
            bytes.effect_allocations[1],
        ),
        (
            "memory:Vulkan retired effect allocations",
            bytes.effect_allocations[2],
        ),
    ] {
        memory(
            name,
            "vulkan_allocation",
            ("process", 0),
            value,
            size,
            false,
        );
    }
    for (name, value) in [
        ("memory:Vulkan upload ring", bytes.upload_ring),
        (
            "memory:Vulkan pending commit staging",
            bytes.commit_capacities[0],
        ),
        (
            "memory:Vulkan inflight commit staging",
            bytes.commit_capacities[1],
        ),
        (
            "memory:Vulkan free commit staging",
            bytes.commit_capacities[2],
        ),
        (
            "memory:Vulkan spare commit staging",
            bytes.commit_capacities[3],
        ),
    ] {
        memory(name, "capacity", ("process", 0), value, size, false);
    }
}

fn tagged_name(category: stilra_sys_vulkan_api::vk::Category) -> &'static str {
    use stilra_sys_vulkan_api::vk::Category::*;
    match category {
        Scanout => "memory:Vulkan tagged scanout",
        ClientImport => "memory:Vulkan tagged client import",
        ShmUpload => "memory:Vulkan tagged shm upload",
        RenderTargets => "memory:Vulkan tagged render targets",
        Staging => "memory:Vulkan tagged staging",
        Cursor => "memory:Vulkan tagged cursor",
        Other => "memory:Vulkan tagged other",
    }
}
