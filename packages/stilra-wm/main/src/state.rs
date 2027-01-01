mod pixel_storage;
pub use pixel_storage::PixelStorage;

pub(crate) mod access;
pub(crate) mod arrange;
mod geometry;
pub(crate) mod init;
pub(crate) mod layers;
pub(crate) mod lifecycle;
pub use crate::output::outputs::Output;
mod id_index;
mod parents;
pub(crate) use id_index::IdLookups;
pub(crate) use parents::{MAX_NESTING_DEPTH, NestingError, SurfaceIndex, check_nesting};
pub(crate) mod pass;
pub(crate) mod place;
mod surface;
pub(crate) mod surface_outputs;
pub(crate) use surface_outputs::output_bit;
pub(crate) mod surface_scale;
pub use surface::Surface;
pub(crate) use surface::{Configure, Decoration, FocusIndicator, InputRegionUpdate, Material};
pub use wm_surface_model::size_sync::SizeSync;
pub(crate) mod time_scale;
pub(crate) mod toplevel;
pub(crate) mod window;

use crate::{
    render::Damage,
    spawn::Programs,
    trace::{Event, Trace},
};

use std::io;

use wayland_protocols::xdg::shell::server::{xdg_surface::XdgSurface, xdg_toplevel};

use wayland_server::{Resource, protocol::wl_surface::WlSurface};

use wm_core::{
    focus::Desktop,
    layout::{Layout, Rect},
};

/// Everything the compositor knows, grouped by the part that owns it.
///
/// Fields drop in this order: captures and client buffers go before the renderer they used,
/// the windows after it.
pub struct State {
    pub(crate) diagnostics: crate::diagnostics::Diagnostics,

    // Clients and the session.
    pub(crate) capture: crate::capture::Capture,
    pub(crate) consent: crate::capture::consent::Consent,
    /// When client buffers may be read and when they are released.
    pub(crate) sync: crate::commit::sync::BufferSync,
    pub(crate) shell: crate::handlers::ShellState,
    pub(crate) panel: crate::handlers::panel::Panel,
    pub(crate) x: crate::xwayland::XState,
    pub(crate) selection: crate::handlers::Selection,
    pub(crate) session: crate::session::SessionState,

    // Input.
    pub(crate) pointer: crate::input::pointer::PointerState,
    pub(crate) ime: crate::handlers::input_method::InputMethod,
    pub(crate) seat: crate::input::Seat,
    pub(crate) serial: u32,

    // Drawing.
    /// Renderer state: Vulkan device, colour pipeline, animations, effects.
    pub(crate) render: crate::render::Renderer,
    pub(crate) direct: crate::render::direct::DirectScanout,
    /// The monitors while several are drawn; one of them has its parts in this struct.
    pub(crate) views: crate::render::views::Views,
    pub(crate) clock: wm_view_model::frame_clock::FrameClock,
    pub(crate) frame: PixelStorage,
    pub(crate) shm: crate::commit::shm_state::ShmState,
    pub(crate) dirty: Damage,
    pub(crate) callbacks: crate::render::frame_callbacks::FrameCallbacks,
    pub(crate) overlays: wm_view_model::overlays::Overlays,

    // Windows and their arrangement.
    pub(crate) scratch: parents::Scratch,
    pub(crate) surfaces: Vec<Surface>,
    pub(crate) model: Desktop,
    pub(crate) trace: Trace,
    pub(crate) drag: Option<crate::drag::Drag>,
    pub(crate) next_id: u32,
    pub(crate) focused: Option<WlSurface>,
    pub(crate) demand_focus: Option<u32>,
    pub(crate) cleanup: lifecycle::quiet::Cleanup,
    pub(crate) style: crate::config::style::Style,

    // Outputs. `w` and `h` span all of them, in physical pixels.
    pub(crate) w: i32,
    pub(crate) h: i32,
    /// Output scale; layout and clients use `w`, `h` divided by it.
    pub(crate) scale: crate::scale::Scale,
    /// Never empty; index 0 is the primary output.
    pub(crate) outputs: Vec<Output>,
    pub(crate) displays: crate::output::displays::Displays,
    pub(crate) hdr: crate::output::hdr::HdrPolicy,
}
