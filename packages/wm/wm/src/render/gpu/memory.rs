//! Renderer memory gauges for the profiler.

use super::Renderer;

impl Renderer {
    pub(crate) fn sample_memory(&self, size: (i32, i32)) {
        use stilra_trace::profile::memory;

        let bytes = self.canvas.memory();

        for (name, value) in [
            ("memory:Vulkan canvas", bytes.canvas),
            ("memory:Vulkan swapchain", bytes.swapchain),
            ("memory:Vulkan blur backdrop targets", bytes.backdrops),
            ("memory:Vulkan color targets", bytes.output_stage),
            ("memory:Vulkan upload staging", bytes.uploads),
            ("memory:Vulkan capture staging", bytes.capture),
            ("memory:Vulkan retired textures", bytes.retired_textures),
        ] {
            memory(name, value, 0, size);
        }

        for texture in self.canvas.texture_memory() {
            let (width, height) = texture.size;
            let size = (width as i32, height as i32);
            memory(
                "memory:Surface Vulkan texture",
                texture.bytes,
                texture.id,
                size,
            );
        }

        for heap in self.canvas.heap_memory() {
            memory(
                "memory:Vulkan heap usage",
                heap.usage as usize,
                heap.index,
                (0, 0),
            );
            memory(
                "memory:Vulkan heap budget",
                heap.budget as usize,
                heap.index,
                (0, 0),
            );
        }
    }
}
