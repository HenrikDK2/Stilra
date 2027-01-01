//! The renderer slice of `State`: everything that turns the scene into pixels.

/// Renderer state owned by `State`: the Vulkan renderer and its device-loss
/// recovery, the dma-buf copier sharing its device, the output colour
/// pipeline (SDR/HDR, colour control, night light), animations and whether
/// any surface needs effects.
pub struct Renderer {
    pub gpu: Option<crate::GpuRenderer>,
    pub gpu_recovery: Option<wm_gpu::lost::Recovery>,
    pub copier: wm_commit_model::copier::Copier,
    pub sdr_output: Option<Box<wm_view_model::sdr_stage::SdrOutput>>,
    /// Tuning and ICC profile the SDR stage follows while it is dropped for a
    /// neutral night light.
    pub sdr_source: Option<(
        wm_settings::config::ColorTuning,
        Option<stilra_color::IccProfile>,
    )>,
    /// The SDR stage on the CRTC color tables (`kms-hw-gamma`).
    pub sdr_hardware: wm_view_model::sdr_stage::SdrHardware,
    pub output_color: Option<Box<wm_view_model::output_color::OutputColor>>,
    pub color_control: wm_view_model::color_control::ColorControl,
    pub anim: crate::anim::Animations,
    pub effects_enabled: bool,
    pub night: wm_view_model::night_light::Night,
}

impl Renderer {
    /// The Vulkan canvas, for whoever only stages texture uploads.
    pub fn canvas(&mut self) -> Option<&mut stilra_sys_vulkan_canvas::Canvas> {
        self.gpu.as_mut().map(|gpu| &mut gpu.core.canvas)
    }

    /// No Vulkan device yet and the default colours.
    pub fn new() -> std::io::Result<Self> {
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
            night: wm_view_model::night_light::Night::new()?,
        })
    }
}
