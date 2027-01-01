use crate::foregrounds::Foregrounds;
use wm_settings::config::HdrMode;

/// Which outputs run in HDR, and the settings that decide it.
#[derive(Default)]
pub struct HdrPolicy {
    pub active: bool,
    pub foregrounds: Foregrounds,
    pub per_output: Option<bool>,
    /// `output NAME { hdr }` of the loaded config, kept for runtime re-evaluation.
    pub named: Vec<(String, HdrMode)>,
    /// `output { hdr }` of the loaded config: the mode of outputs without their own.
    pub global: Option<HdrMode>,
    /// `stilra hdr` runtime modes; they win over config until persisted or restart.
    pub overrides: Vec<(String, HdrMode)>,
    /// `hdr = auto` state of each output that has run it.
    pub auto: Vec<(String, wm_kms_plan::plan::hdr::Auto)>,
}
