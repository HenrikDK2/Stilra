//! Renderer memory gauges for the profiler.

use crate::Renderer;

impl Renderer {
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

        for heap in self.canvas.heap_memory() {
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
    bytes: &stilra_sys_vulkan::vk::CanvasMemory,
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
    bytes: &stilra_sys_vulkan::vk::CanvasMemory,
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
