mod pixel_storage;
mod renderer;
pub use pixel_storage::PixelStorage;
pub use renderer::Renderer;

mod access;
mod arrange;
mod buffer_sync;
mod clock;
mod commit;
mod commit_damage;
pub(crate) mod commit_fast;
mod frame_callbacks;
pub(crate) use frame_callbacks::overdue;
mod geometry;
mod init;
pub(crate) mod layers;
mod lazy;
mod lazy_leave;
pub(crate) mod lifecycle;
pub use crate::output::outputs::Output;
mod id_index;
mod parents;
pub(crate) use id_index::IdLookups;
pub(crate) use parents::SurfaceIndex;
mod pass;
pub(crate) mod scaled;
pub(crate) use scaled::Downscale;
mod shm;
pub(crate) mod shm_copy;
mod shm_gpu;
mod shm_restore;
mod shm_state;
mod size_sync;
mod surface;
mod surface_outputs;
pub(crate) use surface_outputs::output_bit;
mod surface_scale;
pub use size_sync::SizeSync;
pub use surface::Surface;
pub(crate) use surface::{Decoration, FocusIndicator, InputRegionUpdate, Material, SurfaceImage};
mod time_scale;
mod views;
mod window;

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
    pub(crate) sync: buffer_sync::BufferSync,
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
    pub(crate) render: Renderer,
    pub(crate) direct: crate::render::direct::DirectScanout,
    /// The monitors while several are drawn; one of them has its parts in this struct.
    pub(crate) views: views::Views,
    pub(crate) clock: clock::FrameClock,
    pub(crate) frame: PixelStorage,
    pub(crate) shm: shm_state::ShmState,
    pub(crate) dirty: Damage,
    pub(crate) callbacks: frame_callbacks::FrameCallbacks,
    pub(crate) overlays: crate::config::overlays::Overlays,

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
