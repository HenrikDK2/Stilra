use wm_core::config::HdrMode;

/// Which outputs run in HDR, and the settings that decide it.
#[derive(Default)]
pub(crate) struct HdrPolicy {
    pub(crate) active: bool,
    pub(crate) foregrounds: crate::render::hdr_surface::Foregrounds,
    pub(crate) per_output: Option<bool>,
    /// `output NAME { hdr }` of the loaded config, kept for runtime re-evaluation.
    pub(crate) named: Vec<(String, HdrMode)>,
    /// `output { hdr }` of the loaded config: the mode of outputs without their own.
    pub(crate) global: Option<HdrMode>,
    /// `stilra hdr` runtime modes; they win over config until persisted or restart.
    pub(crate) overrides: Vec<(String, HdrMode)>,
    /// `hdr = auto` state of each output that has run it.
    pub(crate) auto: Vec<(String, crate::backend::kms::plan::hdr::Auto)>,
}
