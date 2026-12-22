// The renderer slice of `State`: everything that turns the scene into pixels.

/// Renderer state owned by `State`: the Vulkan renderer and its device-loss
/// recovery, the dma-buf copier sharing its device, the output colour
/// pipeline (SDR/HDR, colour control, night light), animations and whether
/// any surface needs effects.
pub struct Renderer {
    pub gpu: Option<crate::gpu::Renderer>,
    pub(crate) gpu_recovery: Option<crate::gpu::lost::Recovery>,
    pub(crate) copier: crate::commit::dmabuf::copier::Copier,
    pub sdr_output: Option<Box<crate::render::sdr_output::SdrOutput>>,
    /// Tuning and ICC profile the SDR stage follows while it is dropped for a
    /// neutral night light.
    pub(crate) sdr_source: Option<(
        wm_core::config::ColorTuning,
        Option<stilra_color::IccProfile>,
    )>,
    /// The SDR stage on the CRTC color tables (`kms-hw-gamma`).
    pub(crate) sdr_hardware: crate::render::sdr_hardware::SdrHardware,
    pub output_color: Option<Box<crate::render::output_color::OutputColor>>,
    pub(crate) color_control: crate::render::color_control::ColorControl,
    pub anim: crate::animation::Animations,
    pub effects_enabled: bool,
    pub(crate) night: crate::render::night_light::Night,
}

impl Renderer {
    /// The Vulkan canvas, for whoever only stages texture uploads.
    pub(crate) fn canvas(&mut self) -> Option<&mut stilra_sys_vulkan::vk::Canvas> {
        self.gpu.as_mut().map(|gpu| &mut gpu.core.canvas)
    }

    /// No Vulkan device yet and the default colours.
    pub(crate) fn new() -> std::io::Result<Self> {
        Ok(Self {
            gpu: None,
            gpu_recovery: None,
            copier: Default::default(),
            sdr_output: None,
            sdr_source: None,
            sdr_hardware: Default::default(),
            output_color: None,
            color_control: Default::default(),
            anim: Default::default(),
            effects_enabled: false,
            night: crate::render::night_light::Night::new()?,
        })
    }
}
