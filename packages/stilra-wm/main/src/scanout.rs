//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

pub(crate) use wm_gpu_frame::scanout::*;

pub(crate) mod composed;

pub(crate) mod import;

pub(crate) mod refusal;
