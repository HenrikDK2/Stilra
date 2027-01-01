//! Per-surface state: roles, committed image, layout and protocol bookkeeping, grouped by what
//! it describes.

mod image;
mod look;
mod roles;
mod traits;

pub(crate) use image::{InputRegionUpdate, StagedCommit, SurfaceImage, SurfaceRegions};
pub(crate) use look::{ContentHints, Decoration, FocusIndicator, Material};
pub(crate) use roles::{
    Configure, Configures, ContentArea, DragIcon, LayerRole, PopupRoles, StackOrder, WindowRole,
    XwaylandRole,
};
pub(crate) use wm_commit_model::frames::{SurfaceFrames, SurfaceTrace};

use super::*;

pub struct Surface {
    pub(crate) trace: SurfaceTrace,
    pub(crate) dma: crate::commit::dmabuf::fence::Pending,
    pub(crate) held: Option<crate::render::direct::DirectPresent>,
    pub(crate) hints: ContentHints,
    pub scaling: crate::commit::viewport::SurfaceScale,
    /// Explicit sync (`wp_linux_drm_syncobj_surface_v1`) points and shown acquire fence.
    pub(crate) sync: Option<Box<crate::commit::syncobj::SurfaceSync>>,
    pub x: crate::xwayland::XSurface,
    pub(crate) xwayland: XwaylandRole,
    pub(crate) material: Material,
    pub(crate) regions: SurfaceRegions,
    pub(crate) popups: PopupRoles,
    pub sub: Option<Box<crate::commit::subsurfaces::Subsurface>>,
    pub obj: WlSurface,
    pub id: u32,
    pub xdg: Option<XdgSurface>,
    pub(crate) window: WindowRole,
    pub(crate) layer_shell: LayerRole,
    /// `ext_session_lock_surface_v1` role: covers the output while the session is locked.
    pub(crate) lock: Option<crate::handlers::session_lock::LockSurface>,
    pub(crate) drag: DragIcon,
    /// Scale of the output this surface is on (largest overlap; children
    /// follow their root). Buffers are placed and sizes sent at it.
    pub scale: crate::scale::Scale,
    /// Outputs `wl_surface.enter` was sent for, as `output_bit`s.
    pub(crate) entered: u32,
    /// The output its frames follow.
    pub output: Option<u32>,
    /// The last such output, kept while nothing shows the surface.
    pub(crate) last_output: Option<u32>,
    pub(crate) order: StackOrder,
    pub mapped: bool,
    pub map_generation: u64,
    pub commit_generation: u64,
    pub rect: Option<Rect>,
    /// Animated geometry and opacity this frame; `None` draws at `rect`.
    pub visual: Option<crate::animation::Visual>,
    pub active: bool,
    pub(crate) decoration: Decoration,
    pub(crate) staged: StagedCommit,
    pub(crate) frames: SurfaceFrames,
    pub damage: Damage,
    pub(crate) image: SurfaceImage,
    pub(crate) content: ContentArea,
    /// In a captured toplevel's tree: while hidden, its frame callbacks and presentation
    /// feedback follow the capture stream (`capture/window/hidden.rs`).
    pub(crate) captured: bool,
    pub(crate) configures: Configures,
    pub(crate) size: SizeSync,
}
