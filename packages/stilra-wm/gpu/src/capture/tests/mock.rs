//! Minimal `RenderCanvas` mock for `wm_gpu::capture` unit tests without Vulkan hardware.
use super::*;
use std::io;
use std::os::fd::BorrowedFd;
use std::rc::Rc;
use stilra_sys_dmabuf::dmabuf::Udmabuf;
use stilra_sys_vulkan_api::vk::{
    CanvasMemory, Category, GlobalPriority, GpuSubmitTiming, GpuTiming, HeapMemory, PipelineTiming,
    ProbeFailure, RenderCanvas, RenderDevice, TextureMemory,
};

pub(super) struct MockDevice;

impl RenderDevice for MockDevice {
    fn open_with_profile_wait(_: u64, _: bool) -> io::Result<Self> {
        Ok(Self)
    }
    fn park(self, _: u64) {}
    fn take(_: u64) -> Option<Self> {
        None
    }
    fn discard() {}
    fn global_priority(&self) -> GlobalPriority {
        GlobalPriority::Off
    }
    fn name(&self) -> &str {
        "mock"
    }
    fn driver(&self) -> &str {
        "mock"
    }
    fn loader(&self) -> &str {
        "mock"
    }
}

pub(super) struct MockCanvas {
    device: Rc<MockDevice>,
    size: (u32, u32),
    output: Vec<u8>,
    codes: Option<Vec<u8>>,
    pub(super) fail_output: bool,
    pub(super) fail_codes: bool,
}

impl MockCanvas {
    fn with_size(w: u32, h: u32, fill: u8) -> Self {
        Self {
            device: Rc::new(MockDevice),
            size: (w, h),
            output: vec![fill; (w * h * 4) as usize],
            codes: None,
            fail_output: false,
            fail_codes: false,
        }
    }
}

impl RenderCanvas for MockCanvas {
    type Device = MockDevice;
    type Pipelines = ();

    fn pipelines(_: Rc<Self::Device>, _: Option<fn(PipelineTiming)>) -> io::Result<()> {
        Ok(())
    }
    fn new(_: Rc<()>, w: u32, h: u32) -> io::Result<Self> {
        Ok(Self::with_size(w, h, 0))
    }
    fn device(&self) -> &Rc<MockDevice> {
        &self.device
    }
    fn probe_shm_source(&self, _: &Udmabuf) -> std::result::Result<(), ProbeFailure> {
        Err(ProbeFailure {
            step: "udmabuf",
            error: io::Error::other("mock"),
        })
    }
    fn memory(&self) -> CanvasMemory {
        CanvasMemory {
            canvas: 0,
            swapchain: 0,
            backdrops: 0,
            output_stage: 0,
            uploads: 0,
            capture: 0,
            retired_textures: 0,
            effect_allocations: [0; 3],
            upload_ring: 0,
            commit_capacities: [0; 4],
        }
    }
    fn effect_cache_memory(&self) -> impl Iterator<Item = (u32, (u32, u32), usize)> + '_ {
        std::iter::empty()
    }
    fn texture_memory(&self) -> impl Iterator<Item = TextureMemory> + '_ {
        std::iter::empty()
    }
    fn heap_memory(&self) -> impl Iterator<Item = HeapMemory> {
        std::iter::empty()
    }
    fn tagged_memory() -> [(Category, usize); Category::ALL.len()] {
        Category::ALL.map(|category| (category, 0))
    }
    fn frame(&self) -> u64 {
        0
    }
    fn reap_completed(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn client_wait_ns(&self) -> Option<u64> {
        None
    }
    fn release_unused_upload(&mut self) {}
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn captured_output(&self) -> io::Result<impl Iterator<Item = (Area, &[u8])>> {
        if self.fail_output {
            return Err(io::Error::other("readback failed"));
        }

        let area = Area {
            x: 0,
            y: 0,
            width: self.size.0,
            height: self.size.1,
        };
        Ok(std::iter::once((area, self.output.as_slice())))
    }
    fn captured_codes(&self) -> io::Result<Option<(Area, &[u8])>> {
        if self.fail_codes {
            return Err(io::Error::other("codes failed"));
        }

        let area = Area {
            x: 0,
            y: 0,
            width: self.size.0,
            height: self.size.1,
        };
        Ok(self.codes.as_deref().map(|bytes| (area, bytes)))
    }
    fn mirror(&self) -> io::Result<Option<&[u8]>> {
        Ok(None)
    }
    fn gpu_submit_timing(&self) -> Option<GpuSubmitTiming> {
        None
    }
    fn gpu_timings(&mut self, _: impl FnMut(GpuTiming)) {}
    fn gpu_dependencies(&mut self, _: impl FnMut(u32, u32, u64, Option<u64>)) {}
    fn fence_signal_ns(_: BorrowedFd<'_>) -> Option<u64> {
        None
    }
    fn idle_upload_deadline(&self, _: u64) -> Option<u64> {
        None
    }
    fn trim_idle_uploads(&mut self, _: u64) -> io::Result<Option<u64>> {
        Ok(None)
    }
}

pub(super) fn mock_renderer(w: u32, h: u32, fill: u8) -> Renderer<MockCanvas> {
    let mut renderer = Renderer::new(MockCanvas::with_size(w, h, fill));
    renderer.direct = false;
    renderer
}
