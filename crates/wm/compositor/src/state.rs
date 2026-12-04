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
    fn new(len: usize) -> Self {
        let bytes = vec![0; len + 4095];
        let start = bytes.as_ptr().align_offset(4096);
        Self {
            bytes,
            region: start..start + len,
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

pub struct Surface {
    pub xclient: Option<wayland_server::backend::ClientId>,
    pub xwindow: Option<u32>,
    pub xserial: Option<u64>,
    pub xpending: Option<u64>,
    pub xrole: bool,
    pub xfloating: bool,
    pub xoverride: bool,
    pub xowner: u32,
    pub xpressed: [u64; 4],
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
    pub callbacks: Vec<WlCallback>,
    pub submitted_callbacks: usize,
    pub committed_callbacks: usize,
    pub damage: Damage,
    pub pixels: PixelStorage,
    pub solid_rows: Vec<Option<[u8; 4]>>,
    pub image_w: i32,
    pub image_h: i32,
    pub alpha: bool,
    next_configure: Option<(i32, i32, bool, bool)>,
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
pub struct State {
    pub xclose: Option<u32>,
    pub xwindows_changed: bool,
    pub xfocus: crate::xwayland::FocusDelivery,
    pub xevents: Vec<crate::xwayland::RoutedKey>,
    pub xkeys: crate::xwayland::Keys,
    pub clipboard: crate::handlers::Clipboard,
    pub host: crate::backend::nested::HostEvents,
    pub w: i32,
    pub h: i32,
    pub frame: Vec<u8>,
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
    pub apps: Vec<wm_core::config::App>,
    pub keys: wm_core::config::Keys,
    pub binding_mod: u32,
    pub exit: bool,
    pub seq: u64,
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
            frame: vec![0; w as usize * h as usize * 4],
            dirty,
            child_queue: Vec::new(),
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
            apps: Vec::new(),
            keys: Default::default(),
            binding_mod,
            exit: false,
            seq: 0,
        })
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }
    pub fn new_surface(&mut self, obj: WlSurface) {
        let id = self.next_id;
        self.next_id += 1;
        self.child_queue.reserve(self.surfaces.len() + 1);
        let xclient = obj
            .client()
            .filter(|c| c.get_data::<crate::xwayland::Peer>().is_some())
            .map(|c| c.id());
        self.xwindows_changed |= xclient.is_some();
        self.surfaces.push(Surface {
            xclient,
            xwindow: None,
            xserial: None,
            xpending: None,
            xrole: false,
            xfloating: false,
            xoverride: false,
            xowner: 0,
            xpressed: [0; 4],
            popup: None,
            sub: None,
            obj,
            id,
            xdg: None,
            limits: Default::default(),
            pending_limits: Default::default(),
            initial_float: None,
            anchor_buffer: (false, false),
            stack_root: None,
            parent_id: None,
            ever_floated: false,
            resize_serial: None,
            prefer_size: false,
            app_id: None,
            title: String::new(),
            pass_combos: Vec::new(),
            top: None,
            layer: None,
            anchor: 0,
            requested: (0, 0),
            stack: 0,
            interactive: false,
            mapped: false,
            commit_generation: 0,
            traced_map: false,
            rect: None,
            active: false,
            border: false,
            pending: None,
            callbacks: Vec::with_capacity(4),
            submitted_callbacks: 0,
            committed_callbacks: 0,
            damage: Damage::new(self.w, self.h),
            pixels: PixelStorage::default(),
            solid_rows: vec![],
            image_w: 0,
            image_h: 0,
            alpha: false,
            configured: None,
            next_configure: None,
        });
    }
    pub fn surface_mut(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.surfaces.iter_mut().find(|s| s.obj == *obj)
    }
}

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
