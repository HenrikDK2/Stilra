//! Frame damage lives in `wm_core::damage`; what arranging damages in `wm_render::damage`.
pub use wm_core::damage::Damage;

pub(crate) use wm_render::damage::DamageSurface;
