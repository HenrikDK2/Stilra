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
    pub fn prepare(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.cleanup();
        self.model.reserve(self.surfaces.len());
        let surface = self.surface_mut(obj)?;
        surface.limits = Default::default();
        surface.pending_limits = Default::default();
        surface.initial_float = None;
        surface.anchor_buffer = (false, false);
        surface.resize_serial = None;
        surface.parent_id = None;
        surface.ever_floated = false;
        surface.prefer_size = false;
        surface.traced_map = false;
        surface.configured = None;
        surface.next_configure = None;
        surface.pixels = PixelStorage::default();
        surface.solid_rows = Vec::new();
        Some(surface)
    }
    pub fn cleanup(&mut self) {
        self.clipboard_cleanup();
        self.keyboards.retain(|k| k.object.is_alive());
        self.outputs.retain(Resource::is_alive);
        self.pointers.retain(Resource::is_alive);
        let mut changed = false;
        self.surfaces.retain_mut(|s| {
            if !s.obj.is_alive()
                || s.dead_sub()
                || s.popup.as_ref().is_some_and(|p| !p.role.is_alive())
                || s.top.as_ref().is_some_and(|o| !o.is_alive())
                || s.layer.as_ref().is_some_and(|o| !o.is_alive())
            {
                if s.mapped {
                    self.model.remove(s.id);
                    if let Some(r) = s.rect.take() {
                        self.dirty.add(r)
                    }
                    changed = true;
                    crate::input::release_window(
                        &mut self.keyboards,
                        s.id,
                        &mut self.serial,
                        self.mods,
                        self.focused.as_ref(),
                        &mut self.trace,
                    );
                    s.mapped = false;
                }
                s.configured = None;
                s.next_configure = None;
                s.image_w = 0;
                s.image_h = 0;
                s.pixels = PixelStorage::default();
                s.solid_rows = Vec::new();
                s.popup = None;
                s.sub = None;
                s.pass_combos.clear();
                s.app_id = None;
                s.title.clear();
                s.top = None;
                s.layer = None;
                s.stack = 0;
            }
            s.obj.is_alive()
        });
        if changed {
            self.arrange()
        }
    }
    pub fn arrange(&mut self) {
        self.xwindows_changed = true;
        let current = self.model.current();
        let full = current.filter(|&id| self.model.fullscreen(id));
        let overlay = self
            .surfaces
            .iter()
            .rev()
            .find(|s| s.layer.is_some() && s.mapped && s.interactive)
            .map(|s| s.id);
        let focus = overlay.or(current);
        let bounds = self.bounds();
        for s in &mut self.surfaces {
            if s.sub.is_some() || s.popup.is_some() || s.xfloating {
                continue;
            }
            let rect = if !s.mapped {
                None
            } else if s.layer.is_some() {
                Some(layer_rect(bounds, s))
            } else if let Some(id) = full {
                (s.id == id).then_some(bounds)
            } else {
                self.model.rect(s.id)
            };
            let active = focus == Some(s.id);
            let border = s.layer.is_none() && full != Some(s.id);
            if rect != s.rect || s.border != border {
                if let Some(r) = s.rect {
                    self.dirty.add(r)
                }
                if let Some(r) = rect {
                    self.dirty.add(r)
                }
            } else if active != s.active
                && border
                && let Some(r) = rect
            {
                self.dirty.borders(r)
            }
            if let (Some(role), Some(r)) = (&s.layer, rect) {
                let cfg = (r.w, r.h, false, false);
                if s.configured != Some(cfg) {
                    self.serial = self.serial.wrapping_add(1);
                    role.configure(self.serial, r.w as u32, r.h as u32);
                    s.configured = Some(cfg);
                }
            }
            s.rect = rect;
            s.active = active;
            s.border = border;
            if rect.is_some() && s.top.is_some() {
                let r = s.content();
                s.next_configure = Some((r.w.max(1), r.h.max(1), active, full == Some(s.id)))
            }
        }
        self.update_stack_roots();
        self.position_children();
        self.position_popups();
        let popup = self
            .surfaces
            .iter()
            .rev()
            .find(|s| {
                s.rect.is_some() && s.popup.as_ref().is_some_and(|p| p.grabbed && !p.dismissed)
            })
            .map(|s| s.id);
        self.change_focus(popup.or(focus));
    }
    pub fn commit_now(&mut self, obj: &WlSurface) {
        let bounds = self.bounds();
        let popup_rect = self
            .surfaces
            .iter()
            .find(|s| s.obj == *obj && s.popup.is_some())
            .and_then(|s| self.popup_rect(s.id));
        let Some(s) = self.surfaces.iter_mut().find(|s| s.obj == *obj) else {
            return;
        };
        s.commit_generation = s.commit_generation.wrapping_add(1);
        if let Some(serial) = s.xpending.take() {
            s.xserial = Some(serial);
            self.xwindows_changed = true;
        }
        let became_fixed = !s.limits.fixed() && s.pending_limits.fixed();
        s.limits = s.pending_limits;
        let auto = s.initial_float.unwrap_or(
            s.parent_id.is_some()
                || s.limits.fixed()
                || s.app_id.as_deref().is_some_and(|id| wm_core::config::App::floats(&self.apps,id)),
        );
        let mut map_change = false;
        if s.configured.is_none() {
            if let (Some(p), Some(x), Some((parent, r))) = (&s.popup, &s.xdg, popup_rect) {
                p.role.configure(
                    r.x.saturating_sub(parent.x),
                    r.y.saturating_sub(parent.y),
                    r.w,
                    r.h,
                );
                self.serial = self.serial.wrapping_add(1);
                x.configure(self.serial);
                s.configured = Some((r.w, r.h, false, false));
            } else if let Some(role) = &s.layer {
                let r = layer_rect(bounds, s);
                self.serial = self.serial.wrapping_add(1);
                role.configure(self.serial, r.w as u32, r.h as u32);
                s.configured = Some((r.w, r.h, false, false));
            } else if s.top.is_some() {
                let r = self.model.next_window().inset();
                s.prefer_size = auto;
                s.next_configure = Some((r.w.max(1), r.h.max(1), true, false));
            }
        }
        if let Some(buffer) = s.pending.take() {
            match buffer {
                Some(buf) => {
                    if let Some(b) = buf.data::<Buffer>()
                        && (s.top.is_some()
                            || s.xclient.is_some()
                            || s.layer.is_some()
                            || s.sub.is_some()
                            || s.popup.is_some())
                    {
                        let w = b.w.min(self.w);
                        let h = b.h.min(self.h);
                        let new_image =
                            !s.mapped || w != s.image_w || h != s.image_h || b.alpha != s.alpha;
                        if new_image {
                            if let Some(rect) = s.rect {
                                self.dirty.add(rect)
                            }
                            s.damage.clear();
                            s.damage.add(Rect::new(0, 0, w, h))
                        }
                        let bytes = w as usize * h as usize * 4;
                        if s.pixels.len() != bytes {
                            s.pixels = PixelStorage::new(bytes)
                        }
                        s.solid_rows
                            .resize(if b.alpha { h as usize } else { 0 }, None);
                        s.image_w = w;
                        s.image_h = h;
                        s.alpha = b.alpha;
                        for r in s.damage.iter() {
                            let r = r.clip(Rect::new(0, 0, w, h));
                            if r.w == 0 || r.h == 0 {
                                continue;
                            }
                            if !b.copy_damage(
                                r,
                                w as usize,
                                new_image,
                                &mut s.pixels,
                                &mut s.solid_rows,
                                &mut self.row_scratch,
                            ) {
                                obj.post_error(0u32, "unreadable shm buffer");
                                return;
                            }
                        }
                        if s.prefer_size && self.model.floating(s.id) {
                            if let Some(r) = self.model.rect(s.id) {
                                let rect =
                                    s.limits.centered((r.x + r.w / 2, r.y + r.h / 2), (w, h));
                                self.model.place(s.id, rect);
                                if let Some(d) = self.drag.as_mut().filter(|d| d.id == s.id) {
                                    d.geometry.rebase(
                                        (self.host.position.0 as i32, self.host.position.1 as i32),
                                        self.model.rect(s.id).unwrap(),
                                    );
                                }
                                map_change = true;
                            }
                            s.prefer_size = false;
                        }
                        if !s.mapped {
                            s.mapped = true;
                            map_change = true;
                            if s.top.is_some() || (s.xwindow.is_some() && !s.xfloating) {
                                let center=s.parent_id.and_then(|id|self.model.rect(id)).unwrap_or(bounds);
                                let geometry=auto.then(||s.limits.centered((center.x+center.w/2,center.y+center.h/2),(w,h)));
                                let rule=s.app_id.as_deref().and_then(|id|wm_core::config::App::placement(&self.apps,id));
                                self.model.insert_with_geometry(s.id,rule,geometry);
                                if auto {
                                    s.prefer_size=false;
                                    s.ever_floated=true;
                                    self.trace.push(Event::Float(s.id,true));
                                }
                            }
                            if (s.top.is_some() || (s.xwindow.is_some() && !s.xoverride))
                                && !s.traced_map
                            {
                                self.trace.push(Event::Number("map", s.id.into()));
                                s.traced_map = true;
                            }
                            for out in &self.outputs {
                                if out.id().same_client_as(&s.obj.id()) {
                                    s.obj.enter(out)
                                }
                            }
                        }
                    }
                    if buf.is_alive() {
                        buf.release()
                    }
                }
                None => {
                    if s.mapped {
                        crate::input::release_window(
                            &mut self.keyboards,
                            s.id,
                            &mut self.serial,
                            self.mods,
                            self.focused.as_ref(),
                            &mut self.trace,
                        );
                        s.mapped = false;
                        s.pixels = PixelStorage::default();
                        s.solid_rows = Vec::new();
                        map_change = true;
                        self.model.remove(s.id);
                        s.resize_serial = None;
                        s.ever_floated = false;
                        s.prefer_size = false;
                        s.configured = None;
                        s.next_configure = None;
                    }
                }
            }
        }
        if let Some(rect) = s.rect {
            let c = s.content();
            for r in s.damage.iter() {
                let r = r.clip(Rect::new(0, 0, c.w, c.h));
                if r.w == 0 || r.h == 0 {
                    continue;
                }
                self.dirty.add(
                    Rect::new(c.x.saturating_add(r.x), c.y.saturating_add(r.y), r.w, r.h)
                        .clip(rect),
                )
            }
        }
        s.committed_callbacks = s.callbacks.len();
        s.damage.clear();
        let id = s.id;
        if became_fixed && s.mapped && !self.model.floating(id) {
            self.set_floating(id, true, None);
        }
        if map_change {
            self.arrange()
        }
    }
    pub fn pending_callbacks(&self) -> bool {
        self.surfaces
            .iter()
            .any(|s| s.rect.is_some() && s.committed_callbacks > 0)
    }
    pub fn callbacks(&mut self) {
        let now = (wm_sys::time::monotonic_ns() / 1_000_000) as u32;
        for s in &mut self.surfaces {
            if s.rect.is_some() {
                for cb in s
                    .callbacks
                    .drain(..std::mem::take(&mut s.committed_callbacks))
                {
                    cb.done(now)
                }
            }
        }
    }
    /// The generated xdg API consumes an owned state array. Serialize it once
    /// after dispatch, coalescing changes to the same toplevel within a batch.
    pub fn flush_configures(&mut self) {
        for s in &mut self.surfaces {
            if s.resize_serial.is_some() && self.model.floating(s.id) {
                continue;
            }
            let Some(cfg) = s.next_configure.take() else {
                continue;
            };
            let (w, h, active, full) = cfg;
            let (w, h) = if s.prefer_size { (0, 0) } else { (w, h) };
            let cfg = (w, h, active, full);
            if Some(cfg) == s.configured {
                continue;
            }
            let (Some(top), Some(xdg)) = (&s.top, &s.xdg) else {
                continue;
            };

            let mut states = Vec::with_capacity(8);
            let mode = if full {
                xdg_toplevel::State::Fullscreen
            } else {
                xdg_toplevel::State::Maximized
            };
            if full || (!s.prefer_size && !self.model.floating(s.id)) {
                states.extend((mode as u32).to_ne_bytes());
            }
            if active {
                states.extend((xdg_toplevel::State::Activated as u32).to_ne_bytes())
            }

            top.configure(w, h, states);
            self.serial = self.serial.wrapping_add(1);
            xdg.configure(self.serial);
            if self.model.floating(s.id) {
                s.resize_serial = Some(self.serial);
            }
            s.configured = Some(cfg);
        }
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
