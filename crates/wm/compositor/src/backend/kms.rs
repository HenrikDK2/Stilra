mod plan;
use crate::{render::Damage, state::State, trace::Event};
use plan::{FORMAT, Result};
pub use plan::{Options, Plan};
use std::{io, os::fd::AsFd};
use wayland_server::{
    Resource,
    protocol::wl_pointer::{Axis, ButtonState},
};
use wm_core::layout::Rect;
use wm_sys::{
    device::vt::Console,
    drm, evdev,
    event::{Poll, StallWatchdog, Timer},
};

struct Buffer {
    fb: u32,
    pitch: usize,
    map: drm::DumbMapping<'static>,
    damage: Damage,
}
impl Buffer {
    fn new(plan: &Plan) -> Result<Self> {
        let (w, h) = (u32::from(plan.mode.hdisplay), u32::from(plan.mode.vdisplay));
        let dumb = plan.card.create_dumb(w, h, 32)?;
        let pitch = dumb.pitch();
        let fb = plan.card.add_fb2(drm::Framebuffer {
            width: w,
            height: h,
            pixel_format: FORMAT,
            handles: [dumb.handle(), 0, 0, 0],
            pitches: [pitch, 0, 0, 0],
            ..Default::default()
        })?;
        let mut damage = Damage::new(w as i32, h as i32);
        damage.add(Rect::new(0, 0, w as i32, h as i32));
        Ok(Self {
            fb,
            pitch: pitch as usize,
            map: dumb.into_mapping()?,
            damage,
        })
    }
    fn paint(&mut self, s: &State, cursor: Option<Rect>) -> Result<()> {
        for r in self.damage.iter() {
            for y in r.y..r.y + r.h {
                let from = 4 * (y * s.w + r.x) as usize;
                self.map.write(
                    y as usize * self.pitch + 4 * r.x as usize,
                    &s.frame[from..from + 4 * r.w as usize],
                )?
            }
        }
        self.damage.clear();
        let Some(cursor) = cursor else { return Ok(()) };
        let cursor = cursor.clip(s.bounds());
        for y in 0..cursor.h {
            let width = cursor.w.min(1 + y / 2) as usize;
            let offset = (cursor.y + y) as usize * self.pitch + cursor.x as usize * 4;
            self.map.write(offset, &[255; 48][..width * 4])?;
            self.map.write(offset, &[0; 4])?;
        }
        self.damage.add(cursor);
        Ok(())
    }
}
fn cursor_image(card: &drm::Card) -> Result<u32> {
    let mut dumb = card.create_dumb(64, 64, 32)?;
    let pitch = dumb.pitch();
    {
        let mut map = dumb.map()?;
        for y in 0..64 {
            let mut row = [0; 256];
            if y < 20 {
                for x in 0..=y / 2 {
                    let c = if x == 0 || x == y / 2 { 0 } else { 255 };
                    row[4 * x..4 * x + 4].copy_from_slice(&[c, c, c, 255])
                }
            }
            map.write(y * pitch as usize, &row)?
        }
    }
    Ok(card.add_fb2(drm::Framebuffer {
        width: 64,
        height: 64,
        pixel_format: u32::from_le_bytes(*b"AR24"),
        handles: [dumb.handle(), 0, 0, 0],
        pitches: [pitch, 0, 0, 0],
        ..Default::default()
    })?)
}
struct CursorPlane<'a> {
    id: u32,
    fb: drm::ScalarProperty<'a>,
    crtc: drm::ScalarProperty<'a>,
    x: drm::ScalarProperty<'a>,
    y: drm::ScalarProperty<'a>,
}
struct KeyboardPointer {
    is_keyboard: bool,
    device: evdev::Device,
    pressed: [bool; 280],
    dropped: bool,
}
pub struct Session<'a> {
    plan: &'a Plan,
    tty: &'a Console,
    poll: &'a Poll,
    watchdog: &'a StallWatchdog,
    active: bool,
    releasing: bool,
    inputs: Vec<Option<KeyboardPointer>>,
    held: [u32; 280],
    vt_keys: u16,
    buffers: [Buffer; 2],
    next: usize,
    initial: drm::AtomicRequest,
    flip: drm::AtomicRequest,
    fb: drm::ScalarProperty<'a>,
    vrr: Option<drm::ScalarProperty<'a>>,
    modeset: bool,
    pending: Option<u64>,
    enabled: bool,
    driver: Option<(u32, u64)>,
    timer: Timer,
    due: bool,
    vblank_cookie: u64,
    cursor: Rect,
    cursor_plane: Option<CursorPlane<'a>>,
    cursor_moved: bool,
}
impl<'a> Session<'a> {
    pub fn new(
        plan: &'a Plan,
        tty: &'a Console,
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        let card = &plan.card;
        card.set_master()
            .map_err(|e| format!("DRM master: {e}; requires foreground seat and DRM access"))?;
        let buffers = [Buffer::new(plan)?, Buffer::new(plan)?];
        let blob = card.mode_blob(&plan.mode)?;
        let hdr = plan
            .hdr_metadata
            .as_ref()
            .map(|bytes| card.create_blob(bytes))
            .transpose()?;
        let mut initial = card.atomic_request();
        let mut flip = card.atomic_request();
        let mut fb = None;
        let mut vrr = None;
        let image = plan.cursor.and_then(|_| cursor_image(card).ok());
        let mut cursor_plane = None;
        if let (Some(id), Some(_)) = (plan.cursor, image) {
            let prop = |key: &str| -> Result<_> {
                let p = plan
                    .props
                    .iter()
                    .find(|p| p.0 == id && p.1 == key)
                    .ok_or("missing cursor property")?;
                Ok(card.scalar_property(p.2)?)
            };
            cursor_plane = Some(CursorPlane {
                id,
                fb: prop("FB_ID")?,
                crtc: prop("CRTC_ID")?,
                x: prop("CRTC_X")?,
                y: prop("CRTC_Y")?,
            });
        }
        for (obj, key, id, value) in &plan.props {
            let prop = card.scalar_property(*id)?;
            if Some(*obj) == plan.cursor {
                let value = match key.as_str() {
                    "FB_ID" => image.unwrap_or(0).into(),
                    "CRTC_ID" if image.is_none() => 0,
                    _ => *value,
                };
                initial.set(*obj, &prop, value)?;
                if image.is_some() && matches!(key.as_str(), "CRTC_X" | "CRTC_Y") {
                    flip.set(*obj, &prop, value)?
                }
                continue;
            }
            let value = match key.as_str() {
                "MODE_ID" => blob.into(),
                "HDR_OUTPUT_METADATA" => hdr.unwrap_or(0).into(),
                "FB_ID" => buffers[0].fb.into(),
                _ => *value,
            };
            initial.set(*obj, &prop, value)?;
            match key.as_str() {
                "FB_ID" => {
                    flip.set(*obj, &prop, value)?;
                    fb = Some(prop)
                }
                "VRR_ENABLED" => {
                    flip.set(*obj, &prop, 0)?;
                    vrr = Some(prop)
                }
                _ => {}
            }
        }
        let timer = Timer::new()?;
        poll.watch(timer.as_fd(), 7)?;
        poll.watch(card.as_fd(), 6)?;
        Ok(Self {
            poll,
            watchdog,
            plan,
            tty,
            active: true,
            releasing: false,
            inputs: vec![],
            held: [0; 280],
            vt_keys: 0,
            buffers,
            next: 0,
            initial,
            flip,
            fb: fb.ok_or("no FB_ID")?,
            vrr,
            modeset: true,
            pending: None,
            enabled: false,
            driver: None,
            timer,
            due: false,
            vblank_cookie: u64::MAX,
            cursor_plane,
            cursor_moved: false,
            cursor: Rect::new(0, 0, 12, 20),
        })
    }
    fn open_inputs(&mut self) -> Result<()> {
        let mut keyboard = false;
        for (path, d, is_keyboard) in plan::readable_inputs(false)? {
            if let Err(e) = d.grab(true) {
                eprintln!("skipping {}: {e}", path.display());
                continue;
            }
            let keys = match d.key_state() {
                Ok(keys) => keys,
                Err(e) => {
                    eprintln!("skipping {}: cannot read key state: {e}", path.display());
                    continue;
                }
            };
            let mut pressed = [false; 280];
            for i in [29, 97, 56, 100, 42, 54, 125, 126] {
                pressed[i] = keys[i / 8] & (1 << (i % 8)) != 0;
                self.held[i] += u32::from(pressed[i]);
            }
            self.poll.watch(d.as_fd(), 16 + self.inputs.len() as u64)?;
            keyboard |= is_keyboard;
            self.inputs.push(Some(KeyboardPointer {
                is_keyboard,
                device: d,
                pressed,
                dropped: false,
            }))
        }
        if !keyboard {
            return Err("no accessible evdev keyboard for emergency exit".into());
        }
        Ok(())
    }
    fn drop_master(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.enabled)
            && let Some(vrr) = &self.vrr
        {
            let mut request = self.plan.card.atomic_request();
            let _ = request
                .set(self.plan.crtc, vrr, 0)
                .and_then(|()| request.commit(0, 0));
        }
        self.plan.card.drop_master()
    }
    fn finish_release(&mut self) -> Result<()> {
        self.drop_master()?;
        self.tty.release()?;
        self.active = false;
        self.releasing = false;
        Ok(())
    }
    pub fn switch(&mut self, release: bool, s: &mut State) -> Result<()> {
        if self.active != release || self.releasing || !self.tty.active()? {
            return Ok(());
        }
        if release {
            for slot in 0..self.inputs.len() {
                if self.inputs[slot].is_some() {
                    self.release_pressed(slot, s);
                }
            }
            self.inputs.clear();
            self.held.fill(0);
            self.vt_keys = 0;
            s.reset_input();
            self.timer.set(0)?;
            self.releasing = true;
            if self.pending.is_none() {
                self.finish_release()?
            }
        } else {
            self.tty.acquire()?;
            // A second switch can be pending by the time VT_RELDISP consumes the ack.
            if !self.tty.active()? {
                return Ok(());
            }
            self.plan.card.set_master()?;
            self.active = true;
            self.modeset = true;
            self.due = false;
            s.dirty.add(s.bounds())
        }
        Ok(())
    }
    pub fn dispatch(&mut self, token: u64, s: &mut State) -> Result<()> {
        if token == 6 {
            for e in self.plan.card.read_events(&mut [0; 4096])? {
                let e = e?;
                if self.pending == Some(e.user_data) {
                    self.pending = None;

                    let ns =
                        u64::from(e.seconds) * 1_000_000_000 + u64::from(e.microseconds) * 1000;
                    if e.page_flip {
                        s.trace.push(Event::Number("present", e.user_data));
                        s.trace.push(Event::Number("present_kernel_ns", ns));
                    }
                    for f in &mut s.surfaces {
                        let n = std::mem::take(&mut f.submitted_callbacks);
                        f.committed_callbacks -= n;
                        for cb in f.callbacks.drain(..n) {
                            cb.done((ns / 1_000_000) as u32)
                        }
                    }

                    if self.releasing {
                        self.finish_release()?
                    } else if self.enabled {
                        let interval = 1_000_000_000 / u64::from(self.plan.floor);
                        self.timer.set(
                            (ns + interval.saturating_sub(1_000_000))
                                .saturating_sub(wm_sys::time::monotonic_ns())
                                .clamp(1, interval),
                        )?
                    }
                }
            }
            return Ok(());
        }
        if token == 7 {
            self.timer.consume()?;
            self.due = true;
            return Ok(());
        }
        let slot = (token - 16) as usize;
        let mut batch = [evdev::InputEvent::default(); 32];
        loop {
            let Some(d) = self.inputs.get_mut(slot).and_then(Option::as_mut) else {
                return Ok(());
            };
            let count = match d.device.read_events(&mut batch) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Ok(n) if n > 0 => n,
                result => {
                    eprintln!("input disconnected: {result:?}");
                    self.release_pressed(slot, s);
                    self.inputs[slot] = None;
                    if !self
                        .inputs
                        .iter()
                        .flatten()
                        .any(|device| device.is_keyboard)
                    {
                        eprintln!("last keyboard disconnected; ending KMS session");
                        s.exit = true;
                    }
                    return Ok(());
                }
            };
            for e in &batch[..count] {
                let time = (wm_sys::time::monotonic_ns() / 1_000_000) as u32;
                let down = e.value == 1;
                let device = self.inputs[slot].as_mut().unwrap();
                if device.dropped {
                    if (e.kind, e.code) == (0, 0) {
                        device.dropped = false;
                        self.release_pressed(slot, s);
                    }
                    continue;
                }
                match (e.kind, e.code) {
                    (0, 3) => device.dropped = true,
                    (1, code) if matches!(code, 0..=255 | 272..=279) && (down || e.value == 0) => {
                        let i = usize::from(code);
                        let pressed = &mut device.pressed[i];
                        if std::mem::replace(pressed, down) == down {
                            continue;
                        }
                        let count = &mut self.held[i];
                        if down {
                            *count += 1
                        } else {
                            *count -= 1
                        }
                        if *count != u32::from(down) {
                            continue;
                        }
                        if code >= 272 {
                            s.pointer_button(
                                time,
                                code.into(),
                                if down {
                                    ButtonState::Pressed
                                } else {
                                    ButtonState::Released
                                },
                            );
                            continue;
                        }
                        let held = |left: usize, right: usize| {
                            self.held[left] != 0 || self.held[right] != 0
                        };
                        let ctrl_alt = held(29, 97) && held(56, 100);
                        let binding = if s.binding_mod == wm_core::keymap::ALT {
                            held(56, 100)
                        } else {
                            held(125, 126)
                        };
                        if down
                            && ((ctrl_alt && code == 14) || (code == 18 && binding && held(42, 54)))
                        {
                            s.trace.push(Event::Key(code.into(), true));
                            s.trace.push(Event::Action("exit"));
                            s.exit = true;
                            return Ok(());
                        }
                        if matches!(code,59..=68|87..=88) {
                            let vt = if code <= 68 { code - 58 } else { code - 76 };
                            let bit = 1 << (vt - 1);
                            if down && ctrl_alt {
                                s.trace.push(Event::Key(code.into(), true));
                                self.vt_keys |= bit;
                                self.tty.switch(vt)?;
                                continue;
                            }
                            if !down && self.vt_keys & bit != 0 {
                                s.trace.push(Event::Key(code.into(), false));
                                self.vt_keys &= !bit;
                                continue;
                            }
                        }
                        if down || s.pressed[i] {
                            s.key(time, code.into(), down)
                        }
                    }
                    (2, code @ 0..=1) => {
                        let (ox, oy) = s.host.position;
                        let delta = f64::from(e.value);
                        let (x, y) = if code == 0 {
                            ((ox + delta).clamp(0., f64::from(s.w - 1)), oy)
                        } else {
                            (ox, (oy + delta).clamp(0., f64::from(s.h - 1)))
                        };
                        self.cursor_moved = true;
                        s.motion(time, x, y);
                        self.cursor.x = x as i32;
                        self.cursor.y = y as i32;
                    }
                    (2, code @ (6 | 8)) => {
                        for p in s.pointer_targets() {
                            p.axis(
                                time,
                                if code == 8 {
                                    Axis::VerticalScroll
                                } else {
                                    Axis::HorizontalScroll
                                },
                                f64::from(e.value) * if code == 8 { -10.0 } else { 10.0 },
                            );
                            if p.version() >= 5 {
                                p.frame()
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    fn release_pressed(&mut self, slot: usize, s: &mut State) {
        let time = (wm_sys::time::monotonic_ns() / 1_000_000) as u32;
        for (code, down) in self.inputs[slot]
            .as_mut()
            .unwrap()
            .pressed
            .iter_mut()
            .enumerate()
        {
            if !std::mem::take(down) {
                continue;
            }
            self.held[code] -= 1;
            if self.held[code] != 0 {
                continue;
            }
            match code {
                272..=279 => s.pointer_button(time, code as u32, ButtonState::Released),
                59..=68 => {
                    self.vt_keys &= !(1 << (code - 59));
                    if s.pressed[code] {
                        s.key(time, code as u32, false);
                    }
                }
                87..=88 => {
                    self.vt_keys &= !(1 << (code - 77));
                    if s.pressed[code] {
                        s.key(time, code as u32, false);
                    }
                }
                _ if s.pressed[code] => s.key(time, code as u32, false),
                _ => {}
            }
        }
    }
    fn submit_callbacks(s: &mut State) {
        for f in &mut s.surfaces {
            f.submitted_callbacks = if f.rect.is_some() {
                f.committed_callbacks
            } else {
                0
            };
        }
    }
    pub fn draw(&mut self, s: &mut State) -> Result<()> {
        if !self.active || self.pending.is_some() || s.exit {
            return Ok(());
        }
        let id = s.model.current();
        let driver = id.and_then(|id| {
            s.surfaces
                .iter()
                .find(|f| f.id == id && f.rect.is_some())
                .map(|f| (id, f.commit_generation))
        });
        let enabled = self.plan.floor > 0
            && driver.is_some()
            && (self.plan.policy == "always"
                || (self.plan.policy == "fullscreen"
                    && id.is_some_and(|id| s.model.fullscreen(id))));
        let changed = enabled != self.enabled;
        if !self.modeset && !changed && !self.due {
            if enabled && driver == self.driver {
                return Ok(());
            }
            if s.dirty.iter().next().is_none() && !self.cursor_moved {
                if !enabled && s.pending_callbacks() {
                    self.plan
                        .card
                        .next_vblank(self.plan.pipe, self.vblank_cookie)?;
                    self.pending = Some(self.vblank_cookie);
                    self.vblank_cookie = self.vblank_cookie.wrapping_sub(1);
                    Self::submit_callbacks(s);
                }
                return Ok(());
            }
        }
        for r in s.dirty.iter() {
            for b in &mut self.buffers {
                b.damage.add(r)
            }
        }
        s.compose();
        let b = &mut self.buffers[self.next];
        b.paint(s, self.cursor_plane.is_none().then_some(self.cursor))?;
        let mut initial;
        let req = if self.modeset {
            initial = self.initial.clone();
            for id in self.plan.card.plane_ids()? {
                if id == self.plan.plane || Some(id) == self.plan.cursor {
                    continue;
                }
                let p = self.plan.card.plane(id)?;
                if p.crtc == self.plan.crtc {
                    for key in ["FB_ID", "CRTC_ID"] {
                        let prop = p
                            .properties
                            .get(key)
                            .ok_or("missing plane attachment property")?;
                        initial.set(id, &self.plan.card.scalar_property(prop.id)?, 0)?;
                    }
                }
            }
            &mut initial
        } else {
            &mut self.flip
        };
        req.set(self.plan.plane, &self.fb, b.fb.into())?;
        if let Some(prop) = &self.vrr {
            req.set(self.plan.crtc, prop, enabled.into())?
        }
        if let Some(p) = &self.cursor_plane {
            req.set(p.id, &p.x, self.cursor.x as u64)?;
            req.set(p.id, &p.y, self.cursor.y as u64)?
        }
        let flags = drm::PAGE_FLIP_EVENT
            | if self.modeset {
                drm::ALLOW_MODESET
            } else {
                drm::NONBLOCK
            };
        s.seq += 1;
        let commit = |request: &drm::AtomicRequest| {
            if !self.modeset {
                return request.commit(flags, s.seq);
            }
            // Give the blocking commit and the work following it separate deadlines.
            self.watchdog.restart();
            let result = request.commit(flags, s.seq);
            self.watchdog.restart();
            result
        };
        if let Err(e) = commit(req) {
            if !self.modeset {
                return Err(e.into());
            }
            let Some(p) = self.cursor_plane.take() else {
                return Err(e.into());
            };
            eprintln!("cursor plane rejected ({e}); using software cursor");
            req.set(p.id, &p.fb, 0)?;
            req.set(p.id, &p.crtc, 0)?;
            self.initial.set(p.id, &p.fb, 0)?;
            self.initial.set(p.id, &p.crtc, 0)?;
            b.paint(s, Some(self.cursor))?;
            commit(req)?;
        }
        let previously_enabled = std::mem::replace(&mut self.enabled, enabled);
        if self.modeset {
            self.open_inputs()?;
        }
        self.cursor_moved = false;
        s.trace.push(Event::Number("frame", s.seq));
        Self::submit_callbacks(s);
        self.pending = Some(s.seq);
        self.next ^= 1;
        self.driver = driver;
        self.modeset = false;
        self.due = false;
        if previously_enabled {
            self.timer.set(0)?
        }
        Ok(())
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.drop_master();
        }
    }
}
