mod pixel_storage;
pub use pixel_storage::PixelStorage;

mod arrange;
mod commit;
mod geometry;
pub(crate) mod layers;
mod lifecycle;
mod pass;
mod output_scale;
mod scaled;
mod shm;
mod size_sync;
pub use size_sync::SizeSync;
mod time_scale;
mod window;

use crate::{
    handlers::Buffer,
    render::Damage,
    spawn::Programs,
    trace::{Event, Trace},
};

use std::{
    fs::File,
    io::{self, Write},
};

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
pub struct Surface {
    pub(crate) dma: crate::handlers::linux_dmabuf::fence::Pending,
    pub(crate) held: Option<crate::render::direct::DirectPresent>,
    pub has_committed_buffer: bool,
    pub tearing: crate::handlers::tearing_control::Hints,
    pub scaling: crate::handlers::viewporter::SurfaceScale,
    pub representation: Option<Box<crate::handlers::color_representation::RepresentationState>>,
    pub color: Option<Box<crate::handlers::color_management::SurfaceColor>>,
    pub xclient: Option<wayland_server::backend::ClientId>,
    pub xwindow: Option<u32>,
    pub xserial: Option<u64>,
    pub xpending: Option<u64>,
    pub xrole: bool,
    pub xfloating: bool,
    pub xoverride: bool,
    pub xowner: u32,
    pub xpressed: [u64; 4],
    pub blur: crate::effects::BackgroundBlur,
    pub opaque: crate::effects::Region,
    pub pending_opaque: Option<crate::effects::Region>,
    pub settings: wm_core::config::Effects,
    pub effects: wm_core::config::Effects,
    pub force_opaque: bool,
    pub popup: Option<crate::handlers::Popup>,
    pub sub: Option<Box<crate::handlers::Subsurface>>,
    pub obj: WlSurface,
    pub id: u32,
    pub xdg: Option<XdgSurface>,
    pub limits: wm_core::floating::Limits,
    pub pending_limits: wm_core::floating::Limits,
    pub initial_float: Option<bool>,
    pub anchor_buffer: (bool, bool),
    pub stack_root: Option<u32>,
    pub parent_id: Option<u32>,
    pub resize_serial: Option<u32>,
    pub ever_floated: bool,
    pub prefer_size: bool,
    pub app_id: Option<String>,
    pub title: String,
    pub map_generation: u64,
    pub pass_combos: Vec<wm_core::config::Combo>,
    pub top: Option<XdgToplevel>,
    pub layer: Option<ZwlrLayerSurfaceV1>,
    /// Layer-shell namespace; empty for other roles.
    pub layer_namespace: String,
    pub initial_layer: i8,
    pub layer_layout: layers::LayerLayout,
    pub pending_layer: layers::LayerLayout,
    pub layer_bounds: Rect,
    pub stack: i8, // background -2, bottom -1, windows 0, top 1, overlay 2
    pub mapped: bool,
    pub commit_generation: u64,
    traced_map: bool,
    pub rect: Option<Rect>,
    /// Animated geometry and opacity this frame; `None` draws at `rect`.
    pub visual: Option<crate::animation::Visual>,
    pub active: bool,
    pub border: bool,
    /// Border colors from config and app rules.
    pub outline: wm_core::config::Outline,
    /// Border color drawn now (straight RGBA); fades between the outline colors.
    pub border_color: [u8; 4],
    pub pending: Option<Option<WlBuffer>>,
    pub presentation: crate::handlers::presentation::Feedback,
    pub callbacks: Vec<WlCallback>,
    pub submitted_callbacks: usize,
    pub completed_callbacks: usize,
    pub committed_callbacks: usize,
    pub damage: Damage,
    pub pixels: PixelStorage,
    pub ten_bit: bool,
    pub hdr: Option<Box<crate::render::hdr_surface::Image>>,
    pub solid_rows: Vec<Option<[u8; 4]>>,
    pub image_w: i32,
    pub image_h: i32,
    pub alpha: bool,
    /// In a captured toplevel's tree: while hidden, its frame callbacks and presentation
    /// feedback follow the capture stream (`capture/window_hidden.rs`).
    pub(crate) captured: bool,
    pub(crate) next_configure: Option<(i32, i32, bool, bool)>,
    pub(crate) configured: Option<(i32, i32, bool, bool)>,
    pub(crate) size: SizeSync,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: surface state"
)]
pub struct State {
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
    pub clipboard: crate::handlers::Clipboard,
    pub(crate) cursor: crate::handlers::cursor_shape::Cursor,
    pub(crate) activation: crate::handlers::activation::Activation,
    pub(crate) toplevel_icons: crate::handlers::toplevel_icon::ToplevelIcons,
    pub(crate) input_lock: crate::handlers::input_lock::InputLock,
    pub host: crate::backend::nested::HostEvents,
    pub w: i32,
    pub h: i32,
    pub hdr_active: bool,
    pub pixel_pool: Option<stilra_sys::pool::Pool>,
    pub output_color: Option<Box<crate::render::output_color::OutputColor>>,
    pub gpu: Option<crate::gpu::Renderer>,
    pub(crate) presented: Option<crate::render::direct::DirectPresent>,
    pub(crate) direct_target: fn(&Buffer) -> crate::render::direct::PresentPath,
    /// The backend presents CPU-readable dma-bufs without a copy: headless always, KMS
    /// while plane scanout runs (set each frame by the KMS draw).
    pub(crate) direct_dmabuf: bool,
    pub(crate) allow_tearing: bool,
    pub(crate) pointer_focus: crate::pointer::PointerFocus,
    pub(crate) async_flip: bool,
    pub(crate) present_path: Option<crate::render::direct::PresentPath>,
    pub(crate) planes: Option<Box<crate::render::planes::Planner>>,
    pub(crate) scanout: Option<Box<crate::backend::kms::scanout::Scanout>>,
    pub frame: PixelStorage,
    pub(crate) frame_image: Option<crate::render::visibility::FrameImage>,
    pub(crate) first_buffer: Option<(u32, crate::render::direct::DirectPresent)>,
    row_scratch: PixelStorage,
    pub dirty: Damage,
    pub notice: crate::notice::Notice,
    pub banner: Option<crate::overlay::Banner>,
    pub child_queue: Vec<(WlSurface, bool)>,
    pub surfaces: Vec<Surface>,
    pub model: Desktop,
    pub trace: Trace,
    pub programs: Programs,
    pub consumed_buttons: u8,
    pub drag: Option<crate::drag::Drag>,
    pub pressed_button: Option<(u32, u32, u32)>,
    pub grab_serial: Option<u32>,
    pub serial: u32,
    pub next_id: u32,
    pub keyboards: Vec<crate::input::Keyboard>,
    pub pointers: Vec<WlPointer>,
    pub outputs: Vec<WlOutput>,
    pub(crate) xdg_outputs: Vec<crate::handlers::output::XdgOutput>,
    /// Output scale; layout and clients use `w`, `h` divided by it.
    pub scale: crate::scale::Scale,
    pub demand_focus: Option<u32>,
    pub focused: Option<WlSurface>,
    pub keymap: File,
    pub keymap_size: u32,
    pub mods: [u32; 4],
    pub pressed: [bool; 768],
    pub routes: [crate::input::KeyRoute; 768],
    pub window: wm_core::config::Effects,
    pub outline: wm_core::config::Outline,
    pub anim: crate::animation::Animations,
    pub backdrop: crate::effects::Cache,
    pub effects_enabled: bool,
    pub apps: Vec<wm_core::config::App>,
    pub keys: wm_core::config::Keys,
    pub binding_mod: u32,
    pub exit: bool,
    pub seq: u64,
    pub presentation_seq: u64,
}

impl State {
    pub fn new(
        w: i32,
        h: i32,
        programs: Programs,
        trace: Trace,
        binding_mod: u32,
        layouts: Vec<Layout>,
    ) -> io::Result<Self> {
        let mut keymap = stilra_sys::memory::anonymous_file()?;
        let us = stilra_keymap::US_XKB;
        keymap.write_all(us.as_bytes())?;
        keymap.write_all(&[0])?;
        stilra_sys::memory::seal(&keymap)?;
        let mut dirty = Damage::new(w, h);
        dirty.add(Rect::new(0, 0, w, h));
        Ok(Self {
            capture: Default::default(),
            share: Default::default(),
            policy: crate::capture::policy::Policy::load(),
            copier: Default::default(),
            dma_poll: std::rc::Rc::new(stilra_sys::event::Poll::new()?),
            dma_release: Default::default(),
            panel: Default::default(),
            xkeys: Default::default(),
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
            w,
            h,
            first_buffer: None,
            row_scratch: PixelStorage::default(),
            pixel_pool: None,
            output_color: None,
            hdr_active: false,
            gpu: None,
            presented: None,
            direct_target: |_| crate::render::direct::PresentPath::Direct,
            direct_dmabuf: false,
            allow_tearing: true,
            pointer_focus: Default::default(),
            async_flip: false,
            present_path: None,
            planes: None,
            scanout: None,
            frame_image: None,
            frame: PixelStorage::output(w as usize * h as usize * 4),
            dirty,
            child_queue: Vec::new(),
            color_protocol: Default::default(),
            surfaces: Vec::new(),
            model: Desktop::new(layouts, w, h),
            trace,
            programs,
            notice: crate::notice::Notice::new()?,
            banner: None,
            consumed_buttons: 0,
            drag: None,
            pressed_button: None,
            grab_serial: None,
            serial: 1,
            next_id: 1,
            keyboards: vec![],
            pointers: vec![],
            foreign: Default::default(),
            outputs: vec![],
            xdg_outputs: vec![],
            scale: crate::scale::Scale::ONE,
            demand_focus: None,
            focused: None,
            keymap,
            keymap_size: us.len() as u32 + 1,
            mods: [0; 4],
            pressed: [false; 768],
            routes: [crate::input::KeyRoute::Focus; 768],
            window: Default::default(),
            outline: Default::default(),
            anim: Default::default(),
            backdrop: Default::default(),
            effects_enabled: false,
            apps: Vec::new(),
            keys: Default::default(),
            binding_mod,
            exit: false,
            seq: 0,
            presentation_seq: 0,
        })
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }

    /// Output size in logical units.
    pub fn logical_size(&self) -> (i32, i32) {
        self.scale.size_to_logical((self.w, self.h))
    }

    pub fn surface_mut(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.surfaces.iter_mut().find(|s| s.obj == *obj)
    }
}
