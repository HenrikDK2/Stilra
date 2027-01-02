//! Composition leaves over `State`: plane scene, mirror painting, effect propagation, GPU targets and audit, ghosts and pointer-follow focus.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod gpu_audit;
pub mod gpu_ghost;
pub mod gpu_targets;
pub mod mirror_paint;
pub mod plane_scene;
pub mod pointer_follow;
pub mod propagation;
