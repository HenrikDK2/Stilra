//! Extension traits of the compositor state and surfaces, imported as one glob.

pub(crate) use crate::diagnostics::frames::DiagnosticsFramesState as _;
pub(crate) use crate::diagnostics::mapping::MappingState as _;
pub(crate) use crate::diagnostics::mapping::MappingSurface as _;
pub(crate) use crate::output::output_scale::OutputScaleState as _;
pub(crate) use crate::output::output_size::OutputSizeState as _;
pub(crate) use crate::output::outputs::OutputsState as _;
pub(crate) use crate::profile::motion::ProfileMotionState as _;
pub(crate) use crate::profile::surfaces::ProfileSurfacesState as _;
pub(crate) use crate::session::idle::blank::IdleBlankState as _;
pub(crate) use crate::session::idle::evaluate::IdleEvaluateState as _;
pub(crate) use crate::session::idle::logind::IdleLogindState as _;
pub(crate) use crate::session::idle::stages::IdleStagesState as _;
pub(crate) use crate::session::idle::supply::IdleSupplyState as _;
pub(crate) use crate::session::idle::veil::IdleVeilState as _;
pub(crate) use crate::session::notice::SessionNoticeState as _;
pub(crate) use crate::session::spawn::SessionSpawnState as _;
pub(crate) use crate::session::spawn::screenshot::SpawnScreenshotState as _;
pub(crate) use crate::state::access::AccessState as _;
pub(crate) use crate::state::init::InitState as _;
pub(crate) use crate::state::surface_outputs::SurfaceOutputsState as _;
pub(crate) use crate::state::surface_scale::SurfaceScaleState as _;
pub(crate) use crate::state::surface_scale::SurfaceScaleSurface as _;
pub(crate) use crate::state::time_scale::TimeScaleState as _;
pub(crate) use crate::trace::TraceState as _;
