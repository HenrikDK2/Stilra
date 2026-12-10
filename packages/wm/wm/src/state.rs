mod pixel_storage;
pub use pixel_storage::PixelStorage;

mod access;
mod arrange;
mod commit;
mod commit_damage;
pub(crate) mod commit_fast;
mod frame_callbacks;
mod geometry;
mod init;
pub(crate) mod layers;
mod lazy;
mod lazy_leave;
mod lifecycle;
pub use crate::output::outputs::Output;
mod pass;
mod scaled;
mod shm;
pub(crate) mod shm_copy;
mod shm_gpu;
mod shm_restore;
mod size_sync;
mod surface;
mod surface_outputs;
pub(crate) use surface_outputs::output_bit;
mod surface_scale;
pub use size_sync::SizeSync;
pub(crate) use surface::InputRegionUpdate;
pub use surface::Surface;
mod time_scale;
mod window;

use crate::{
    handlers::Buffer,
    render::Damage,
    spawn::Programs,
    trace::{Event, Trace},
};

use std::{fs::File, io};

use wayland_protocols::xdg::shell::server::{
    xdg_surface::XdgSurface,
    xdg_toplevel::{self, XdgToplevel},
};

use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
use wayland_server::{
    Resource,
    protocol::{
        wl_buffer::WlBuffer, wl_callback::WlCallback, wl_output::WlOutput, wl_pointer::WlPointer,
        wl_surface::WlSurface,
    },
};

use wm_core::{
    focus::Desktop,
    layout::{Layout, Rect},
};

#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: surface state"
)]
pub struct State {
    pub(crate) mapping_log: crate::diagnostics::Mapping,
    pub(crate) frame_log: crate::diagnostics::Frames,
    pub(crate) profile_capture: crate::profile::Capture,
    pub(crate) presentation_clock: bool,
    pub(crate) diagnostic_time_scale: u32,
    pub(crate) shm_retirement: crate::handlers::ShmRetirement,
    pub(crate) shm_warm: crate::handlers::shm_warm::WarmPools,
    pub(crate) capture: crate::capture::Capture,
    pub(crate) share: crate::handlers::share::Share,
    pub(crate) policy: crate::capture::policy::Policy,
    pub(crate) copier: crate::handlers::linux_dmabuf::copier::Copier,
    pub(crate) dma_poll: std::rc::Rc<stilra_sys::event::Poll>,
    pub(crate) dma_release: crate::handlers::linux_dmabuf::Release,
    pub foreign: crate::handlers::foreign_toplevel::Lists,
    pub panel: crate::handlers::panel::Panel,
    pub color_protocol: crate::handlers::color_management::OutputColor,
    pub xclose: Vec<u32>,
    pub xwindows_changed: bool,
    pub xfocus: crate::xwayland::FocusDelivery,
    pub xevents: Vec<crate::xwayland::RoutedKey>,
    pub xkeys: crate::xwayland::Keys,
    /// Non-primary buttons (bit = code - 274) pressed over a native window and sent to Xwayland.
    pub xbuttons: u8,
    /// X11 clients draw at output pixels (`output { xwayland-scale native }`).
    pub xnative: bool,
    pub clipboard: crate::handlers::Clipboard,
    pub(crate) cursor: crate::handlers::cursor_shape::Cursor,
    pub(crate) activation: crate::handlers::activation::Activation,
    pub(crate) toplevel_icons: crate::handlers::toplevel_icon::ToplevelIcons,
    pub(crate) input_lock: crate::handlers::input_lock::InputLock,
    pub(crate) session_lock: crate::handlers::session_lock::SessionLock,
    pub(crate) ime: crate::handlers::input_method::InputMethod,
    /// Pointer position and the surface under it.
    pub hover: crate::input::hover::Hover,
    /// Live KMS scanout uses native orientation. Rotation there is planned offline.
    pub(crate) output_transforms: bool,
    pub w: i32,
    pub h: i32,
    pub hdr_active: bool,
    pub pixel_pool: Option<stilra_sys::pool::Pool>,
    pub output_color: Option<Box<crate::render::output_color::OutputColor>>,
    pub(crate) color_control: crate::render::color_control::ColorControl,
    pub sdr_output: Option<Box<crate::render::sdr_output::SdrOutput>>,
    pub(crate) night: crate::render::night_light::Night,
    pub(crate) devices: crate::input_devices::Devices,
    pub(crate) gestures: crate::handlers::pointer_gestures::Gestures,
    pub(crate) fake_input: Option<crate::input_devices::source::FakeDevices>,
    pub(crate) idle: crate::session::idle::Idle,
    pub gpu: Option<crate::gpu::Renderer>,
    pub fake_kms_clock: bool,
    pub(crate) gpu_recovery: Option<crate::gpu::lost::Recovery>,
    pub(crate) presented: Option<crate::render::direct::DirectPresent>,
    pub(crate) direct_target: fn(&Buffer) -> crate::render::direct::PresentPath,
    /// The backend presents CPU-readable dma-bufs without a copy: headless always, KMS
    /// while plane scanout runs (set each frame by the KMS draw).
    pub(crate) direct_dmabuf: bool,
    pub(crate) allow_tearing: bool,
    pub(crate) security: crate::handlers::security_context::Listeners,
    pub(crate) foreign_links: crate::handlers::xdg_foreign::Registry,
    pub(crate) pointer_focus: crate::pointer::PointerFocus,
    pub(crate) async_flip: bool,
    pub(crate) present_path: Option<crate::render::direct::PresentPath>,
    pub(crate) planes: Option<Box<crate::render::planes::Planner>>,
    pub(crate) scanout: Option<Box<crate::backend::kms::scanout::Scanout>>,
    pub(crate) fake_leases: crate::handlers::drm_lease::FakeLeases,
    pub(crate) commit_scheduler: crate::handlers::commit_timing::Scheduler,
    pub frame: PixelStorage,
    pub(crate) frame_image: Option<crate::render::visibility::FrameImage>,
    pub(crate) first_buffer: Option<(u32, crate::render::direct::DirectPresent)>,
    /// Large shm commit copies running off the event loop (`state/shm_copy.rs`).
    pub(crate) shm_copies: shm_copy::ShmCopies,
    /// The deferred commit being applied and its copy: surface id and ticket.
    pub(crate) applying_copy: Option<(u32, shm_copy::Ticket)>,
    /// Occluded surfaces, kept while nothing they depend on changes (`frame_callbacks.rs`).
    pub(crate) occlusion: frame_callbacks::Occlusion,
    row_scratch: PixelStorage,
    pub dirty: Damage,
    pub notice: crate::notice::Notice,
    pub(crate) bell_flash: crate::handlers::system_bell::Flash,
    pub banner: Option<crate::overlay::Banner>,
    pub child_queue: Vec<(WlSurface, bool)>,
    pub surfaces: Vec<Surface>,
    pub model: Desktop,
    pub trace: Trace,
    pub programs: Programs,
    pub consumed_buttons: u8,
    pub drag: Option<crate::drag::Drag>,
    pub pressed_button: Option<(u32, u32, u32)>,
    pub(crate) drag_drop: Option<crate::handlers::dnd::DragDrop>,
    pub(crate) grab_press: Option<crate::handlers::dnd_grab::Press>,
    pub serial: u32,
    pub next_id: u32,
    pub keyboards: Vec<crate::input::Keyboard>,
    pub pointers: Vec<WlPointer>,
    pub(crate) touches: Vec<crate::input_devices::touch::Touch>,
    pub(crate) tablets: crate::handlers::tablet::Tablets,
    /// Never empty; index 0 is the primary output.
    pub outputs: Vec<Output>,
    /// Outputs turned off or unplugged, kept to come back with their id.
    pub(crate) unplugged: Vec<Output>,
    pub wl_outputs: Vec<WlOutput>,
    pub(crate) xdg_outputs: Vec<crate::handlers::output::XdgOutput>,
    /// Output scale; layout and clients use `w`, `h` divided by it.
    pub scale: crate::scale::Scale,
    pub(crate) configured_scale: Option<u32>,
    pub(crate) per_output_hdr: Option<bool>,
    /// `output NAME { hdr }` of the loaded config, kept for runtime re-evaluation.
    pub(crate) named_hdr: Vec<(String, wm_core::config::HdrMode)>,
    /// `output { hdr }` of the loaded config: the mode of outputs without their own.
    pub(crate) global_hdr: Option<wm_core::config::HdrMode>,
    /// `stilra hdr` runtime modes; they win over config until persisted or restart.
    pub(crate) hdr_override: Vec<(String, wm_core::config::HdrMode)>,
    /// `hdr = auto` state of each output that has run it.
    pub(crate) hdr_auto: Vec<(String, crate::backend::kms::plan::hdr::Auto)>,
    pub demand_focus: Option<u32>,
    pub focused: Option<WlSurface>,
    pub keymap: File,
    pub keymap_size: u32,
    pub(crate) keyboard_layouts: Option<crate::input::layouts::Layouts>,
    /// Last group from the backend or a virtual keyboard.
    pub(crate) source_keyboard_group: u32,
    pub mods: [u32; 4],
    pub(crate) caps_initialized: bool,
    pub pressed: [bool; 768],
    pub routes: [crate::input::KeyRoute; 768],
    pub window: wm_core::config::Effects,
    pub theme: stilra_config::Theme,
    pub outline: wm_core::config::Outline,
    pub anim: crate::animation::Animations,
    pub backdrop: crate::effects::Cache,
    pub effects_enabled: bool,
    pub apps: Vec<wm_core::config::App>,
    pub keys: wm_core::config::Keys,
    pub binding_mod: u32,
    pub exit: bool,
    pub greeter: bool,
    pub seq: u64,
    pub presentation_seq: u64,
}
