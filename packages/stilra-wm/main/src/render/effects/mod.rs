//! Effects glue lives in `wm-scene`; re-exported at the old paths.
pub(crate) use wm_scene::effects::EffectsState;
#[cfg(any(feature = "testing", feature = "unit-tests"))]
pub use wm_scene::effects::Scene;
