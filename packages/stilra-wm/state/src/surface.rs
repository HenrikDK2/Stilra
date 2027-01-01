//! Per-surface state: roles, committed image, layout and protocol bookkeeping, grouped by what
//! it describes.

mod image;
mod look;
mod roles;
mod traits;

pub use image::{InputRegionUpdate, StagedCommit, SurfaceImage, SurfaceRegions};
pub use look::{ContentHints, Decoration, FocusIndicator, Material};
pub use roles::{
    Configure, Configures, ContentArea, DragIcon, LayerRole, PopupRoles, StackOrder, WindowRole,
    XwaylandRole,
};
pub use wm_commit_model::frames::{SurfaceFrames, SurfaceTrace};

use wayland_protocols::xdg::shell::server::xdg_surface::XdgSurface;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_core_api::damage::Damage;
use wm_core_api::layout::Rect;
use wm_surface_model::size_sync::SizeSync;

pub struct Surface {
    pub trace: SurfaceTrace,
    pub dma: wm_commit_model::queue::Pending,
    pub held: Option<wm_commit_model::direct::DirectPresent>,
    pub hints: ContentHints,
    pub scaling: wm_commit_model::viewport::SurfaceScale,
    /// Explicit sync (`wp_linux_drm_syncobj_surface_v1`) points and shown acquire fence.
    pub sync: Option<Box<wm_commit_model::syncobj::SurfaceSync>>,
    pub x: wm_xwayland::XSurface,
    pub xwayland: XwaylandRole,
    pub material: Material,
    pub regions: SurfaceRegions,
    pub popups: PopupRoles,
    pub sub: Option<Box<wm_commit_model::subsurface::Subsurface>>,
    pub obj: WlSurface,
    pub id: u32,
    pub xdg: Option<XdgSurface>,
    pub window: WindowRole,
    pub layer_shell: LayerRole,
    /// `ext_session_lock_surface_v1` role: covers the output while the session is locked.
    pub lock: Option<wm_seat_model::session_lock::LockSurface>,
    pub drag: DragIcon,
    /// Scale of the output this surface is on (largest overlap; children
    /// follow their root). Buffers are placed and sizes sent at it.
    pub scale: wm_output::scale::Scale,
    /// Outputs `wl_surface.enter` was sent for, as `output_bit`s.
    pub entered: u32,
    /// The output its frames follow.
    pub output: Option<u32>,
    /// The last such output, kept while nothing shows the surface.
    pub last_output: Option<u32>,
    pub order: StackOrder,
    pub mapped: bool,
    pub map_generation: u64,
    pub commit_generation: u64,
    pub rect: Option<Rect>,
    /// Animated geometry and opacity this frame; `None` draws at `rect`.
    pub visual: Option<wm_view_model::animation_path::Visual>,
    pub active: bool,
    pub decoration: Decoration,
    pub staged: StagedCommit,
    pub frames: SurfaceFrames,
    pub damage: Damage,
    pub image: SurfaceImage,
    pub content: ContentArea,
    /// In a captured toplevel's tree: while hidden, its frame callbacks and presentation
    /// feedback follow the capture stream (`capture/window/hidden.rs`).
    pub captured: bool,
    pub configures: Configures,
    pub size: SizeSync,
}
