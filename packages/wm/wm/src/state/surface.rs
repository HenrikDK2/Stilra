//! Per-surface state: roles, committed image, layout and protocol bookkeeping.

use super::*;

pub(crate) type InputRegionUpdate = crate::handlers::staged::Update<crate::effects::Region>;

#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: surface state"
)]
pub struct Surface {
    pub(crate) log: crate::diagnostics::SurfaceLog,
    pub(crate) dma: crate::handlers::linux_dmabuf::fence::Pending,
    pub(crate) held: Option<crate::render::direct::DirectPresent>,
    pub has_committed_buffer: bool,
    pub tearing: crate::handlers::tearing_control::Hints,
    pub alpha_modifier: crate::handlers::staged::Staged<u32>,
    pub content_type: crate::handlers::staged::Staged<crate::handlers::content_type::Kind>,
    pub scaling: crate::handlers::viewporter::SurfaceScale,
    pub representation: Option<Box<crate::handlers::color_representation::RepresentationState>>,
    pub color: Option<Box<crate::handlers::color_management::SurfaceColor>>,
    /// Explicit sync (`wp_linux_drm_syncobj_surface_v1`) points and shown acquire fence.
    pub(crate) sync: Option<Box<crate::handlers::linux_drm_syncobj::SurfaceSync>>,
    pub xclient: Option<wayland_server::backend::ClientId>,
    pub xwindow: Option<u32>,
    pub xserial: Option<u64>,
    pub xpending: Option<u64>,
    pub xrole: bool,
    pub xfloating: bool,
    /// X11 transients have no desktop model entry.
    pub xtransient_minimized: bool,
    pub xoverride: bool,
    /// `_GTK_FRAME_EXTENTS` of the X11 window (left, right, top, bottom, X units).
    pub xextents: Option<[i32; 4]>,
    pub xowner: u32,
    pub xpid: u32,
    pub xpressed: [u64; 4],
    pub blur: crate::effects::BackgroundBlur,
    pub opaque: crate::effects::Region,
    pub pending_opaque: Option<crate::effects::Region>,
    pub(crate) input_region: Option<crate::effects::Region>,
    pub(crate) pending_input_region: InputRegionUpdate,
    pub settings: wm_core::config::Effects,
    pub effects: wm_core::config::Effects,
    pub force_opaque: bool,
    pub popup: Option<crate::handlers::Popup>,
    pub sub: Option<Box<crate::handlers::Subsurface>>,
    /// Input method popup role: shown by the cursor while an input method is active.
    pub(crate) ime_popup: Option<crate::handlers::input_method::PopupRole>,
    pub obj: WlSurface,
    pub id: u32,
    pub xdg: Option<XdgSurface>,
    pub limits: wm_core::floating::Limits,
    pub pending_limits: wm_core::floating::Limits,
    pub initial_float: Option<bool>,
    pub anchor_buffer: (bool, bool),
    pub stack_root: Option<u32>,
    /// Dock-preview peek draw rank above all windows (1 = lowest lifted); 0 keeps the order.
    pub lift: u8,
    pub parent_id: Option<u32>,
    /// An `xdg_dialog_v1` marked this toplevel modal for its parent.
    pub modal: bool,
    pub resize_serial: Option<u32>,
    pub ever_floated: bool,
    pub prefer_size: bool,
    pub app_id: Option<String>,
    /// `xdg_toplevel_tag_v1` tag; app rules labeled `tag:<name>` match it.
    pub tag: Option<String>,
    pub title: String,
    pub map_generation: u64,
    pub pass_combos: Vec<wm_core::config::Combo>,
    pub top: Option<XdgToplevel>,
    pub layer: Option<ZwlrLayerSurfaceV1>,
    /// `ext_session_lock_surface_v1` role: covers the output while the session is locked.
    pub(crate) lock: Option<crate::handlers::session_lock::LockSurface>,
    /// Layer-shell namespace; empty for other roles.
    pub layer_namespace: String,
    pub initial_layer: i8,
    pub layer_layout: layers::LayerLayout,
    pub pending_layer: layers::LayerLayout,
    pub layer_bounds: Rect,
    /// Output id a layer surface sits on; 0 for other roles.
    pub layer_output: u32,
    /// Scale of the output this surface is on (largest overlap; children
    /// follow their root). Buffers are placed and sizes sent at it.
    pub scale: crate::scale::Scale,
    /// Scale of the output, including when X11 buffer units differ.
    pub(super) decoration_scale: crate::scale::Scale,
    /// Outputs `wl_surface.enter` was sent for, as `output_bit`s.
    pub(crate) entered: u32,
    pub stack: i8, // background -2, bottom -1, windows 0, top 1, overlay 2
    pub(crate) drag_icon: bool,
    pub(crate) drag_offset: (i32, i32),
    pub(crate) pending_drag_offset: Option<(i32, i32)>,
    pub mapped: bool,
    pub commit_generation: u64,
    pub profile_received_ns: u64,
    /// Last `lazy::gate` mask traced for this surface.
    pub profile_lazy_gate: u32,
    /// Surface-coordinate damage pixels and the buffer rect `viewport_damage` mapped them to,
    /// for the next `surface-buffer-viewport` instant.
    pub profile_viewport_damage: Option<(u64, Rect)>,
    /// Whether the WM-16 `surface-oversized` marker was traced for this image size.
    pub profile_oversized: std::cell::Cell<(i32, i32)>,
    pub(super) traced_map: bool,
    pub rect: Option<Rect>,
    /// Animated geometry and opacity this frame; `None` draws at `rect`.
    pub visual: Option<crate::animation::Visual>,
    pub active: bool,
    pub border: bool,
    pub(crate) tiled_outline: bool,
    pub(crate) outline_corners: crate::render::outline::Corners,
    /// Inputs `outline_corners` was detected from (alpha windows and popups).
    pub(crate) corner_key: Option<crate::render::corner_key::CornerKey>,
    /// Border colors from config and app rules.
    pub outline: wm_core::config::Outline,
    /// Border color drawn now (straight RGBA); fades between the outline colors.
    pub border_color: [u8; 4],
    /// Focus indicator marks this window when active (set by arrange).
    pub marked: bool,
    /// Indicator style is the top-center handle rather than the outline.
    pub handle_style: bool,
    /// Handle bar color drawn now (straight RGBA, alpha 0 when hidden).
    pub handle_color: [u8; 4],
    pub(crate) pending: crate::handlers::staged::Update<WlBuffer>,
    /// A request since the last commit may have changed double-buffered state
    /// (`handlers::pending`); clean means the next commit carries only frame callbacks.
    pub(crate) pending_dirty: bool,
    pub presentation: crate::handlers::presentation::Feedback,
    pub(crate) timing: crate::handlers::commit_timing::SurfaceTiming,
    pub callbacks: Vec<WlCallback>,
    pub output: Option<u32>,
    pub callback_head: u64,
    pub submitted_callbacks: usize,
    pub(crate) vblank_callbacks: usize,
    pub completed_callbacks: usize,
    pub committed_callbacks: usize,
    pub damage: Damage,
    pub pixels: PixelStorage,
    /// The Vulkan texture is the only copy of the image: `pixels` is empty until
    /// `State::materialize_pixels` reads it back.
    pub(crate) lazy: bool,
    /// The texture was lost with its device: the next commit copies the whole image.
    pub(crate) pixels_lost: bool,
    /// Send the toplevel's current configure again (new serial, same state): its client
    /// repaints when its texture was lost and it has no other reason to commit.
    pub(crate) resend_configure: bool,
    /// The shm buffer of the last commit, not held (`shm_restore`).
    pub(crate) shm_source: Option<wayland_server::Weak<WlBuffer>>,
    /// Row-diff payoff of large client damage: at `DIFF_OFF` or below the diff is skipped
    /// until the score counts back up (content changes everywhere).
    pub(crate) diff_score: i8,
    /// One hash per image row of a textured-only surface (`shm_copy::diff`); empty when
    /// unknown. A commit that damages the whole image uploads only rows whose hash changed.
    pub(crate) row_hashes: Vec<u64>,
    /// Counts every change of what `row_hashes` describes: a diff taken against an older
    /// table is discarded.
    pub(crate) row_epoch: u32,
    pub ten_bit: bool,
    pub hdr: Option<Box<crate::render::hdr_surface::Image>>,
    pub(crate) solid_pixel: Option<[u8; 4]>,
    pub solid_rows: Vec<Option<[u8; 4]>>,
    pub image_w: i32,
    pub image_h: i32,
    /// Pixels of a role-less surface, for `wl_pointer.set_cursor`.
    pub(crate) cursor_pixels: Option<crate::handlers::cursor_surface::CursorPixels>,
    /// `xdg_surface.set_window_geometry` as sent, logical `(x, y, w, h)`; applied on commit.
    pub pending_geometry: Option<(i32, i32, i32, i32)>,
    /// Committed window geometry, logical.
    pub window_geometry: Option<(i32, i32, i32, i32)>,
    /// Window geometry in image pixels, clamped to the image; `None` is the whole image.
    pub geometry: Option<Rect>,
    pub alpha: bool,
    /// In a captured toplevel's tree: while hidden, its frame callbacks and presentation
    /// feedback follow the capture stream (`capture/window_hidden.rs`).
    pub(crate) captured: bool,
    pub(crate) next_configure: Option<(i32, i32, bool, bool)>,
    pub(crate) configured: Option<(i32, i32, bool, bool)>,
    /// `xdg_toplevel` `suspended` as last sent (xdg-shell v6): hidden and shown by nothing.
    pub(crate) suspended: bool,
    pub(crate) size: SizeSync,
}
