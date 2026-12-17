// The renderer slice of `State`: everything that turns the scene into pixels.

/// Renderer state owned by `State`: the Vulkan renderer and its device-loss
/// recovery, the dma-buf copier sharing its device, the output colour
/// pipeline (SDR/HDR, colour control, night light), animations and whether
/// any surface needs effects.
pub struct Renderer {
    pub gpu: Option<crate::gpu::Renderer>,
    pub(crate) gpu_recovery: Option<crate::gpu::lost::Recovery>,
    pub(crate) copier: crate::handlers::linux_dmabuf::copier::Copier,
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
