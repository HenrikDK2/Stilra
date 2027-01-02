//! The compositor's window record, `Surface`, and the indexes over a list of them. It sits above
//! the model crates and below the compositor's behaviour, which extends it through traits.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod anim;
mod arrange_hooks;
mod buffers;
mod geometry;
mod gpu_renderer;
mod id_index;
mod looks;
mod outline;
mod parents;
pub mod picture;
mod queries;
mod renderer;
mod roles;
mod state;
mod surface;

pub use arrange_hooks::ArrangeHooks;
pub use buffers::{BufferImports, ImportsDestroy, attached};
pub use gpu_renderer::GpuRenderer;
pub use id_index::{IdIndex, IdLookups};
pub use outline::{Outline, extents};
pub use parents::{
    ArrangeScratch, MAX_NESTING_DEPTH, NestingError, Scratch, SurfaceIndex, check_nesting,
};
pub use queries::{output_bit, root_of};
pub use renderer::Renderer;
pub use state::State;
pub use surface::{
    Configure, Configures, ContentArea, ContentHints, Decoration, DragIcon, FocusIndicator,
    InputRegionUpdate, LayerRole, Material, PopupRoles, StackOrder, StagedCommit, Surface,
    SurfaceFrames, SurfaceImage, SurfaceRegions, SurfaceTrace, WindowRole, XwaylandRole,
};
