//! The GPU target images of composed frames on the primary plane, including their
//! adaptive depth: a third image grows only when a frame found every image busy, and is
//! freed after a quiet period.
use stilra_sys_vulkan_canvas::{self as vk, Canvas};
use wm_kms_scanout::{
    gpu_target::{self, GpuTargets},
    planes::{Format, PlaneModel, Slot},
    scanout::device::Device,
};
use wm_trace_model::{Event, Trace};

pub struct Composed {
    /// Primary plane formats, from `IN_FORMATS`.
    pub primary: Vec<Format>,
    pub any_modifier: bool,
    pub targets: Option<GpuTargets>,
    /// The image this frame renders into, while its request is built.
    pub frame: Option<usize>,
    /// Targets failed on this renderer (format, import or TEST_ONLY): dumb buffers.
    pub off: bool,
    pub hdr: bool,
    /// Framebuffers of dropped targets, freed after the next flip.
    pub retired: Vec<u32>,
}

pub fn scanout_format(fourcc: [u8; 4], hdr: bool) -> vk::Format {
    if hdr {
        vk::Format::XR30
    } else if fourcc == *b"XR24" {
        vk::Format::XR24
    } else {
        vk::Format::AR24
    }
}

impl Composed {
    pub fn new(model: &PlaneModel) -> Self {
        Self {
            primary: model.primary.formats.clone(),
            any_modifier: model.any_modifier,
            targets: None,
            frame: None,
            off: false,
            hdr: false,
            retired: Vec::new(),
        }
    }

    /// The request shows a GPU image whose fence is not attached yet.
    pub fn awaits_fence(&self, client: bool) -> bool {
        self.frame.is_some() && !client
    }

    pub fn committed(&mut self) {
        if let Some(targets) = &mut self.targets {
            targets.committed();
        }

        self.frame = None;
    }

    pub fn flipped(&mut self, device: &mut (impl Device + ?Sized)) {
        if let Some(targets) = &mut self.targets {
            targets.flipped();
        }

        for fb in self.retired.drain(..) {
            device.remove_fb(fb);
        }
    }

    /// TEST_ONLY refused `format` on `slot`: when that is the GPU target, composed
    /// frames go back to dumb buffers for this renderer.
    pub fn refused(&mut self, slot: Slot, format: Format, trace: &mut Trace) {
        let Some(targets) = &self.targets else {
            return;
        };

        let ours = self
            .frame
            .is_some_and(|index| targets.format(index) == format);

        if slot == Slot::Primary && ours {
            trace.push(Event::Text("kms-gpu-targets off: TEST_ONLY refused".into()));
            self.off = true;
            self.drop_targets();
        }
    }

    /// Forgets the targets (device lost or refused); the backend's dumb buffers show
    /// composed frames until new targets exist. Framebuffers free after the next flip.
    pub fn drop_targets(&mut self) {
        if let Some(targets) = self.targets.take() {
            self.retired.extend(targets.fbs());
        }

        self.frame = None;
    }

    /// The renderer that made the targets is gone; the next one negotiates its own, even if
    /// this one could not use them.
    pub fn lose_targets(&mut self) {
        self.drop_targets();
        self.off = false;
    }

    /// Current and already retired targets, to keep until a replacement modeset.
    pub fn into_framebuffers(mut self) -> Vec<u32> {
        self.drop_targets();
        self.retired
    }

    /// Creates the targets on first use: converts `canvas` to a scanout swapchain and
    /// imports its images. A failure keeps dumb buffers and is traced once.
    pub fn ensure(
        &mut self,
        device: &mut (impl Device + ?Sized),
        canvas: &mut Canvas,
        trace: &mut Trace,
        hdr: bool,
    ) {
        if self.hdr != hdr {
            self.drop_targets();
            self.off = false;
            self.hdr = hdr;
        }

        if self.targets.is_some() || self.off {
            return;
        }

        let result = gpu_target::negotiate(&self.primary, self.any_modifier, hdr)
            .ok_or_else(|| std::io::Error::other("no matching output format on the primary plane"))
            .and_then(|(fourcc, modifiers)| {
                let format = scanout_format(fourcc, hdr);
                let allowed = (!modifiers.is_empty()).then_some(modifiers.as_slice());
                canvas.make_scanout(format, allowed, gpu_target::initial())?;

                let images = (0..canvas.targets())
                    .map(|index| canvas.export(index))
                    .collect::<std::io::Result<Vec<_>>>()?;

                GpuTargets::new(device, &images, fourcc)
            });

        match result {
            Ok(targets) => {
                trace.push(Event::Text(targets.describe().into()));
                self.targets = Some(targets);
            }
            Err(error) => {
                stilra_log::warn!(
                    "kms",
                    "kms: GPU scanout targets unavailable ({error}); dumb buffers"
                );
                trace.push(Event::Text(format!("kms-gpu-targets off: {error}").into()));
                self.off = true;
            }
        }
    }

    /// Picks a slot after any idle image has been retired from both chains.
    pub fn acquire(&mut self, adaptive: bool, shrink: impl FnOnce(usize) -> bool) -> Option<usize> {
        let targets = self.targets.as_mut()?;
        let candidate = targets.acquire()?;
        if adaptive && let Some(fb) = targets.settle(shrink) {
            self.retired.push(fb);
            return targets.acquire();
        }
        Some(candidate)
    }
}
