mod pixel_storage;
pub use pixel_storage::PixelStorage;

mod access;
mod arrange;
mod commit;
mod commit_damage;
mod frame_callbacks;
mod geometry;
pub(crate) mod layers;
mod lazy;
mod lifecycle;
pub use crate::output::outputs::Output;
mod pass;
mod scaled;
mod shm;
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
    /// X11 clients draw at output pixels (`output { xwayland-scale native }`).
    pub xnative: bool,
    pub clipboard: crate::handlers::Clipboard,
    pub(crate) cursor: crate::handlers::cursor_shape::Cursor,
    pub(crate) activation: crate::handlers::activation::Activation,
    pub(crate) toplevel_icons: crate::handlers::toplevel_icon::ToplevelIcons,
    pub(crate) input_lock: crate::handlers::input_lock::InputLock,
    pub(crate) session_lock: crate::handlers::session_lock::SessionLock,
    pub(crate) ime: crate::handlers::input_method::InputMethod,
    pub host: crate::backend::nested::HostEvents,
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
    pub(crate) named_hdr: Vec<(String, bool)>,
    /// `stilra hdr` runtime switches; they win over config until persisted or restart.
    pub(crate) hdr_override: Vec<(String, bool)>,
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

impl State {
    #[expect(
        clippy::too_many_lines,
        reason = "State initialization lists each field in one place"
    )]
    pub fn new(
        w: i32,
        h: i32,
        programs: Programs,
        trace: Trace,
        binding_mod: u32,
        layouts: Vec<Layout>,
    ) -> io::Result<Self> {
        let (keymap, keymap_size) = crate::input::sealed_us_keymap()?;
        Ok(Self {
            mapping_log: Default::default(),
            frame_log: Default::default(),
            profile_capture: Default::default(),
            presentation_clock: false,
            diagnostic_time_scale: 1,
            shm_retirement: Default::default(),
            capture: Default::default(),
            share: Default::default(),
            policy: crate::capture::policy::Policy::load(),
            copier: Default::default(),
            dma_poll: std::rc::Rc::new(stilra_sys::event::Poll::new()?),
            dma_release: Default::default(),
            panel: Default::default(),
            xkeys: Default::default(),
            xnative: true,
            xclose: Vec::new(),
            xwindows_changed: false,
            xfocus: Default::default(),
            xevents: Vec::new(),
            host: Default::default(),
            clipboard: Default::default(),
            cursor: Default::default(),
            activation: Default::default(),
            toplevel_icons: Default::default(),
            input_lock: Default::default(),
            session_lock: Default::default(),
            ime: Default::default(),
            w,
            h,
            first_buffer: None,
            row_scratch: PixelStorage::default(),
            pixel_pool: None,
            output_color: None,
            color_control: Default::default(),
            sdr_output: None,
            hdr_active: false,
            gpu: None,
            fake_kms_clock: false,
            gpu_recovery: None,
            presented: None,
            direct_target: |_| crate::render::direct::PresentPath::Direct,
            direct_dmabuf: false,
            allow_tearing: true,
            security: Default::default(),
            foreign_links: Default::default(),
            pointer_focus: Default::default(),
            async_flip: false,
            present_path: None,
            planes: None,
            scanout: None,
            output_transforms: true,
            fake_leases: Default::default(),
            commit_scheduler: Default::default(),
            frame_image: None,
            frame: PixelStorage::default(),
            dirty: Damage::full(w, h),
            child_queue: Vec::new(),
            color_protocol: Default::default(),
            surfaces: Vec::new(),
            model: Desktop::new(layouts, w, h),
            trace,
            programs,
            notice: crate::notice::Notice::new()?,
            night: crate::render::night_light::Night::new()?,
            devices: Default::default(),
            gestures: Default::default(),
            fake_input: None,
            idle: crate::session::idle::Idle::new()?,
            bell_flash: Default::default(),
            banner: None,
            consumed_buttons: 0,
            drag: None,
            pressed_button: None,
            drag_drop: None,
            grab_press: None,
            serial: 1,
            next_id: 1,
            keyboards: vec![],
            pointers: vec![],
            touches: vec![],
            tablets: Default::default(),
            foreign: Default::default(),
            outputs: vec![Output::new(1, w, h)],
            unplugged: Vec::new(),
            wl_outputs: vec![],
            xdg_outputs: vec![],
            scale: crate::scale::Scale::ONE,
            configured_scale: None,
            per_output_hdr: None,
            named_hdr: Vec::new(),
            hdr_override: Vec::new(),
            demand_focus: None,
            focused: None,
            keymap,
            keymap_size,
            keyboard_layouts: None,
            source_keyboard_group: 0,
            mods: [0; 4],
            caps_initialized: false,
            pressed: [false; 768],
            routes: [crate::input::KeyRoute::Focus; 768],
            window: Default::default(),
            theme: Default::default(),
            outline: Default::default(),
            anim: Default::default(),
            backdrop: Default::default(),
            effects_enabled: false,
            apps: Vec::new(),
            keys: Default::default(),
            binding_mod,
            exit: false,
            greeter: false,
            seq: 0,
            presentation_seq: 0,
        })
    }
}
