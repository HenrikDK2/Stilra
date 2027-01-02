pub(crate) use wm_color_ops::output_color;
pub(crate) use wm_kms::planes;
pub(crate) mod animation;
pub(crate) mod effects;
pub(crate) mod gpu;
pub(crate) mod hdr_surface;

pub(crate) mod color_control;
pub(crate) mod damage;
pub(crate) mod direct;
pub(crate) mod frame_callbacks;
pub(crate) mod night_light;
pub(crate) mod sdr_hardware;
pub(crate) mod views;
pub use damage::Damage;

pub(crate) mod outline;
