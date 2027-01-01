//! The regions a client describes, what the next commit applies and the focus mark. No `State`.

use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_effects::Region;

pub type InputRegionUpdate = wm_buffer::staged::Update<Region>;

/// Opaque and input regions, committed and pending.
#[derive(Default)]
pub struct SurfaceRegions {
    pub opaque: Region,
    pub pending_opaque: Option<Region>,
    pub input: Option<Region>,
    pub pending_input: InputRegionUpdate,
}

/// What the next commit applies.
pub struct StagedCommit {
    pub buffer: wm_buffer::staged::Update<WlBuffer>,
    /// A request since the last commit may have changed double-buffered state
    /// (`handlers::pending`); clean means the next commit carries only frame callbacks.
    pub dirty: bool,
}

impl Default for StagedCommit {
    fn default() -> Self {
        Self {
            buffer: Default::default(),
            dirty: true,
        }
    }
}

/// How the window with the keyboard focus is marked.
pub struct FocusIndicator {
    /// This window is marked when active (set by arrange).
    pub marked: bool,
    /// The mark is the top-center handle rather than the outline.
    pub handle: bool,
    /// Handle bar color drawn now (straight RGBA, alpha 0 when hidden).
    pub handle_color: [u8; 4],
}
