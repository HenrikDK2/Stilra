//! What the X11 window manager asks of the compositor that embeds it.
//!
//! The crate owns the X connection, window tracking, selections, settings and the server
//! process. Everything that changes compositor state (surfaces, layout, focus, clipboard,
//! panel, activation) goes through [`XwmHost`], implemented by the compositor root.

use std::{collections::HashMap, fs::File, os::fd::OwnedFd, path::Path, sync::Arc};

use stilra_x11::{Event, wm::Atoms};
use wayland_server::backend::{ClientData, ClientId};
use wm_core_api::layout::Rect;
use wm_output::scale::Scale;

use crate::{Window, XState};

/// Inputs of one Xwayland start.
pub struct Launch {
    /// Client data of Xwayland's own Wayland connection.
    pub peer: Arc<dyn ClientData>,
    /// The Xwayland binary.
    pub program: &'static Path,
    /// A render node is available, so glamor may run.
    pub render_node: bool,
    /// Cursor theme name and nominal size published to X toolkits.
    pub cursor: (String, u32),
}

/// An ARGB cursor image: premultiplied pixels, row-major.
pub struct CursorImage {
    pub width: u32,
    pub height: u32,
    pub hotspot: (u32, u32),
    pub pixels: Vec<u32>,
}

/// Tracked X windows handed to [`XwmHost::reconcile`] to pair and lay out surfaces.
pub struct Reconcile<'a> {
    pub windows: &'a mut HashMap<u32, Window>,
    /// Xwayland's Wayland client: only its surfaces pair with X windows.
    pub peer: &'a ClientId,
    /// X resource id mask; `window & !mask` names the owning X client.
    pub resource_mask: u32,
}

/// A managed window the compositor placed: the X side configures it to match.
pub struct Managed {
    pub window: u32,
    /// Content rectangle in compositor pixels; `None` while the surface has no rect.
    pub content: Option<Rect>,
    /// `(iconic, fullscreen, floating)` of a mapped, non-override-redirect window.
    pub state: Option<(bool, bool, bool)>,
}

/// Result of [`XwmHost::reconcile`].
pub struct Placement {
    /// X window that holds compositor focus, zero for none.
    pub focus: u32,
    pub managed: Vec<Managed>,
}

/// Compositor services the X11 window manager uses.
pub trait XwmHost {
    /// Compositor-wide Xwayland bookkeeping.
    fn x(&mut self) -> &mut XState;
    /// X pixels per nominal cursor pixel, in 120ths.
    fn cursor_units(&self) -> u32;
    /// X root units: output pixels at native scale, logical units otherwise.
    fn xscale(&self) -> Scale;
    /// The X scale changed: Wayland client cursors follow.
    fn apply_client_cursor(&mut self);
    /// Connector name of the primary monitor; `None` while there is only one.
    fn primary_monitor(&self) -> Option<&str>;
    /// Current cursor theme name and nominal size.
    fn cursor_theme(&self) -> (String, u32);
    /// The themed default arrow at `units` 120ths.
    fn arrow_cursor(&self, units: u32) -> Option<CursorImage>;

    /// Takes the pending writes of X clipboard text to native readers.
    fn clipboard_writes(&mut self) -> Vec<(File, Arc<[u8]>)>;
    /// Takes whether the native clipboard text changed since the last call.
    fn take_native_changed(&mut self) -> bool;
    /// Whether the session lock is active.
    fn locked(&self) -> bool;
    /// Whether an XWayland client may currently read or write the clipboard.
    fn x_clipboard_allowed(&self) -> bool;
    fn has_native_text(&self) -> bool;
    /// Marks native text as changed when there is any, so X learns the owner.
    fn announce_native_text(&mut self);
    /// Streams the native clipboard text into `fd`; false when there is none.
    fn send_native_text(&mut self, fd: OwnedFd) -> bool;
    /// Withdraws the X text whose owner is gone, whatever has the focus.
    fn clear_x_text(&mut self);
    /// Replaces the X text while an XWayland client may write the clipboard.
    fn set_x_text(&mut self, text: Option<Arc<[u8]>>);

    /// Xwayland applied the focus request for `window`: deliver held keys.
    fn finish_focus(&mut self, window: u32);
    fn trace(&mut self, name: &'static str, value: u64);
    /// Pairs surfaces with windows, places them and reports what X must configure.
    fn reconcile(&mut self, view: Reconcile<'_>) -> Placement;
    /// `window` was unmapped (`unmap`) or destroyed: release its surface.
    fn window_gone(&mut self, window: u32, unmap: bool);
    /// Handles iconify, hidden-state and activation messages; true when consumed.
    fn visibility_request(&mut self, atoms: &Atoms, window: u32, kind: u32, event: Event) -> bool;
    /// Surface id of a mapped, tiled window.
    fn tiled_surface(&self, window: u32) -> Option<u32>;
    /// `_NET_WM_MOVERESIZE` on surface `id`.
    fn move_resize(&mut self, id: u32, direction: u32, button: u32);
    fn floating(&self, id: u32) -> bool;
    fn set_floating(&mut self, id: u32, on: bool);
    fn pid_changed(&mut self, window: u32, pid: u32);
    fn title_changed(&mut self, window: u32, title: &str);
    /// Xwayland went away: forget every X window's surface.
    fn xwayland_lost(&mut self);
}
