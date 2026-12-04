mod arrange;
mod commit;
mod lifecycle;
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

/// Keep the kernel's destination page-aligned for packed shm copies.
#[derive(Default)]
pub struct PixelStorage {
    bytes: Vec<u8>,
    region: std::ops::Range<usize>,
}
impl PixelStorage {
    pub(crate) fn new(len: usize) -> Self {
        let bytes = vec![0; len + 4095];
        let start = bytes.as_ptr().align_offset(4096);
        Self {
            bytes,
            region: start..start + len,
        }
    }
    /// Match the source page offset at the first visible output pixel.
    pub(crate) fn align_view(&mut self, dst: usize, src: usize) {
        let start = (self.bytes.as_ptr().align_offset(4096) + src.wrapping_sub(dst) % 4096) % 4096;
        if start != self.region.start {
            let len = self.region.len();
            self.bytes.copy_within(self.region.clone(), start);
            self.region = start..start + len;
        }
    }
}
impl std::ops::Deref for PixelStorage {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.bytes[self.region.clone()]
    }
}
impl std::ops::DerefMut for PixelStorage {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.bytes[self.region.clone()]
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: surface state"
)]
pub struct Surface {
    pub(crate) dma: crate::handlers::linux_dmabuf::fence::Pending,
    pub has_committed_buffer: bool,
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
    pub pass_combos: Vec<wm_core::config::Combo>,
    pub top: Option<XdgToplevel>,
    pub layer: Option<ZwlrLayerSurfaceV1>,
    pub anchor: u32,
    pub requested: (i32, i32),
    pub stack: i8, // background -2, bottom -1, windows 0, top 1, overlay 2
    pub interactive: bool,
    pub mapped: bool,
    pub commit_generation: u64,
    traced_map: bool,
    pub rect: Option<Rect>,
    pub active: bool,
    pub border: bool,
    pub pending: Option<Option<WlBuffer>>,
    pub presentation: crate::handlers::presentation::Feedback,
    pub callbacks: Vec<WlCallback>,
    pub submitted_callbacks: usize,
    pub committed_callbacks: usize,
    pub damage: Damage,
    pub pixels: PixelStorage,
    pub ten_bit: bool,
    pub hdr: Option<Box<crate::render::hdr_surface::Image>>,
    pub solid_rows: Vec<Option<[u8; 4]>>,
    pub image_w: i32,
    pub image_h: i32,
    pub alpha: bool,
    pub(crate) next_configure: Option<(i32, i32, bool, bool)>,
    pub(crate) configured: Option<(i32, i32, bool, bool)>,
}
impl Surface {
    pub fn buffer_rect(&self) -> Rect {
        let c = self.content();
        let x = if self.border && self.anchor_buffer.0 {
            c.x + c.w - self.image_w
        } else {
            c.x
        };
        let y = if self.border && self.anchor_buffer.1 {
            c.y + c.h - self.image_h
        } else {
            c.y
        };
        Rect::new(x, y, self.image_w, self.image_h)
    }
    pub fn content(&self) -> Rect {
        let r = self.rect.unwrap_or_default();
        if self.border { r.inset() } else { r }
    }
}
#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: surface state"
)]
pub struct State {
    pub(crate) dma_poll: std::rc::Rc<wm_sys::event::Poll>,
    pub(crate) dma_release: crate::handlers::linux_dmabuf::Release,
    pub color_protocol: crate::handlers::color_management::OutputColor,
    pub xclose: Option<u32>,
    pub xwindows_changed: bool,
    pub xfocus: crate::xwayland::FocusDelivery,
    pub xevents: Vec<crate::xwayland::RoutedKey>,
    pub xkeys: crate::xwayland::Keys,
    pub clipboard: crate::handlers::Clipboard,
    pub host: crate::backend::nested::HostEvents,
    pub w: i32,
    pub h: i32,
    pub hdr_active: bool,
    pub pixel_pool: Option<wm_sys::pool::Pool>,
    pub output_color: Option<Box<crate::render::output_color::OutputColor>>,
    pub frame: PixelStorage,
    pub(crate) frame_image: Option<crate::render::visibility::FrameImage>,
    row_scratch: PixelStorage,
    pub dirty: Damage,
    pub notice: crate::config::Notice,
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
    pub focused: Option<WlSurface>,
    pub keymap: File,
    pub keymap_size: u32,
    pub mods: [u32; 4],
    pub pressed: [bool; 768],
    pub routes: [crate::input::KeyRoute; 768],
    pub window: wm_core::config::Effects,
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
        let mut keymap = wm_sys::memory::anonymous_file()?;
        let us = include_str!("us.xkb");
        keymap.write_all(us.as_bytes())?;
        keymap.write_all(&[0])?;
        wm_sys::memory::seal(&keymap)?;
        let mut dirty = Damage::new(w, h);
        dirty.add(Rect::new(0, 0, w, h));
        Ok(Self {
            dma_poll: std::rc::Rc::new(wm_sys::event::Poll::new()?),
            dma_release: Default::default(),
            xkeys: Default::default(),
            xclose: None,
            xwindows_changed: false,
            xfocus: Default::default(),
            xevents: Vec::new(),
            host: Default::default(),
            clipboard: Default::default(),
            w,
            h,
            row_scratch: PixelStorage::new(w as usize * 4 * 16),
            pixel_pool: None,
            output_color: None,
            hdr_active: false,
            frame_image: None,
            frame: PixelStorage::new(w as usize * h as usize * 4),
            dirty,
            child_queue: Vec::new(),
            color_protocol: Default::default(),
            surfaces: Vec::new(),
            model: Desktop::new(layouts, w, h),
            trace,
            programs,
            notice: crate::config::Notice::new()?,
            banner: None,
            consumed_buttons: 0,
            drag: None,
            pressed_button: None,
            grab_serial: None,
            serial: 1,
            next_id: 1,
            keyboards: vec![],
            pointers: vec![],
            outputs: vec![],
            focused: None,
            keymap,
            keymap_size: us.len() as u32 + 1,
            mods: [0; 4],
            pressed: [false; 768],
            routes: [crate::input::KeyRoute::Focus; 768],
            window: Default::default(),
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
    pub fn surface_mut(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.surfaces.iter_mut().find(|s| s.obj == *obj)
    }
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: surface state"
)]
fn layer_rect(b: Rect, s: &Surface) -> Rect {
    let (w, h) = s.requested;
    let w = if w == 0 { b.w } else { w.min(b.w) };
    let h = if h == 0 { b.h } else { h.min(b.h) };
    let pos = |mask, first, last, gap| match mask {
        m if m == first => 0,
        m if m == last => gap,
        _ => gap / 2,
    };
    Rect::new(
        pos(s.anchor & 12, 4, 8, b.w - w),
        pos(s.anchor & 3, 1, 2, b.h - h),
        w,
        h,
    )
}
