//! The compositor's window record, `Surface`, and the indexes over a list of them. It sits above
//! the model crates and below the compositor's behaviour, which extends it through traits.

mod geometry;
mod id_index;
mod outline;
mod parents;
mod surface;

pub use id_index::{IdIndex, IdLookups};
pub use outline::{Outline, extents};
pub use parents::{
    ArrangeScratch, MAX_NESTING_DEPTH, NestingError, Scratch, SurfaceIndex, check_nesting,
};
pub use surface::{
    Configure, Configures, ContentArea, ContentHints, Decoration, DragIcon, FocusIndicator,
    InputRegionUpdate, LayerRole, Material, PopupRoles, StackOrder, StagedCommit, Surface,
    SurfaceFrames, SurfaceImage, SurfaceRegions, SurfaceTrace, WindowRole, XwaylandRole,
};
