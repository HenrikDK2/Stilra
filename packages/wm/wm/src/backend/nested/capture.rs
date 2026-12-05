//! VirtualBox-style input capture for the nested window. A click inhibits the host's
//! shortcuts and locks the host pointer, so Super and every other key reach the nested wm
//! and relative motion moves its cursor. The host key (`nested-host-key`, Right Ctrl by
//! default) or losing host keyboard focus releases the capture.

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::GlobalList,
    protocol::{wl_pointer, wl_seat, wl_surface},
};

use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{
    zwp_keyboard_shortcuts_inhibit_manager_v1 as inhibit_manager,
    zwp_keyboard_shortcuts_inhibitor_v1 as inhibitor,
};

use wayland_protocols::wp::pointer_constraints::zv1::client::{
    zwp_locked_pointer_v1 as locked, zwp_pointer_constraints_v1 as constraints,
};

use wayland_protocols::wp::relative_pointer::zv1::client::{
    zwp_relative_pointer_manager_v1 as relative_manager, zwp_relative_pointer_v1 as relative,
};

use wayland_protocols::xdg::shell::client::xdg_toplevel;
use wm_core::config::HostKey;

use crate::state::State;

/// Title without capture support (the host lacks shortcut inhibit).
const TITLE_PLAIN: &str = "Stilra";
const TITLE_IDLE: &str = "Stilra — click to capture";

/// Protocol timestamps are microseconds; the wm works in milliseconds.
const MICROS_PER_MILLI: u64 = 1000;

/// Host objects the capture works with; present only when the host has shortcut inhibit.
struct Host {
    inhibit: inhibit_manager::ZwpKeyboardShortcutsInhibitManagerV1,
    constraints: Option<constraints::ZwpPointerConstraintsV1>,
    relative: Option<relative_manager::ZwpRelativePointerManagerV1>,
    surface: wl_surface::WlSurface,
    toplevel: xdg_toplevel::XdgToplevel,
    seat: wl_seat::WlSeat,
}

/// Objects alive while input is captured.
struct Grab {
    inhibitor: inhibitor::ZwpKeyboardShortcutsInhibitorV1,
    lock: Option<locked::ZwpLockedPointerV1>,
    relative: Option<relative::ZwpRelativePointerV1>,
    /// The host confirmed the lock: relative motion now moves the cursor.
    locked: bool,
}

#[derive(Default)]
pub(crate) struct Capture {
    host: Option<Host>,
    grab: Option<Grab>,
    pub(crate) host_key: HostKey,
    /// The host key press released the capture; its release goes nowhere too.
    swallow_release: bool,
}

impl Capture {
    /// Binds the host protocols for the window `surface` and sets the window title.
    pub(crate) fn bind(
        &mut self,
        globals: &GlobalList,
        queue: &QueueHandle<State>,
        surface: &wl_surface::WlSurface,
        toplevel: &xdg_toplevel::XdgToplevel,
        seat: &wl_seat::WlSeat,
    ) {
        let Ok(inhibit) = globals.bind(queue, 1..=1, ()) else {
            toplevel.set_title(TITLE_PLAIN.into());
            return;
        };

        toplevel.set_title(TITLE_IDLE.into());
        self.host = Some(Host {
            inhibit,
            constraints: globals.bind(queue, 1..=1, ()).ok(),
            relative: globals.bind(queue, 1..=1, ()).ok(),
            surface: surface.clone(),
            toplevel: toplevel.clone(),
            seat: seat.clone(),
        });
    }

    /// A click in the window: capture keyboard and pointer unless already captured.
    pub(crate) fn click(&mut self, pointer: &wl_pointer::WlPointer, queue: &QueueHandle<State>) {
        let Some(host) = &self.host else {
            return;
        };

        if self.grab.is_some() {
            return;
        }

        let lock = host.constraints.as_ref().map(|constraints| {
            constraints.lock_pointer(
                &host.surface,
                pointer,
                None,
                constraints::Lifetime::Oneshot,
                queue,
                (),
            )
        });
        let relative = host
            .relative
            .as_ref()
            .map(|manager| manager.get_relative_pointer(pointer, queue, ()));

        self.grab = Some(Grab {
            inhibitor: host
                .inhibit
                .inhibit_shortcuts(&host.surface, &host.seat, queue, ()),
            lock,
            relative,
            locked: false,
        });
        host.toplevel
            .set_title(format!("Stilra — {} releases", self.host_key.name));
    }

    /// Ends the capture: host shortcuts and the host pointer work again. The host
    /// pointer reappears at `position`, where the nested cursor was.
    pub(crate) fn release(&mut self, position: (f64, f64)) {
        let Some(grab) = self.grab.take() else {
            return;
        };

        grab.inhibitor.destroy();

        if let Some(lock) = grab.lock {
            // The hint is double-buffered: the commit applies it before the unlock.
            if let (true, Some(host)) = (grab.locked, &self.host) {
                lock.set_cursor_position_hint(position.0, position.1);
                host.surface.commit();
            }

            lock.destroy();
        }

        if let Some(relative) = grab.relative {
            relative.destroy();
        }

        if let Some(host) = &self.host {
            host.toplevel.set_title(TITLE_IDLE.into());
        }

        eprintln!("wm: input released");
    }

    /// Handles the host key; true when the key is consumed and must not reach the wm.
    pub(crate) fn key(&mut self, key: u32, pressed: bool, position: (f64, f64)) -> bool {
        if key != self.host_key.code {
            return false;
        }

        if pressed && self.grab.is_some() {
            self.release(position);
            self.swallow_release = true;
            return true;
        }

        if !pressed && self.swallow_release {
            self.swallow_release = false;
            return true;
        }

        false
    }

    /// The host confirmed the pointer lock: the wm draws the cursor, the host hides its own.
    pub(crate) fn locked(&self) -> bool {
        self.grab.as_ref().is_some_and(|grab| grab.locked)
    }
}

impl Dispatch<inhibitor::ZwpKeyboardShortcutsInhibitorV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &inhibitor::ZwpKeyboardShortcutsInhibitorV1,
        event: inhibitor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            inhibitor::Event::Active => {
                eprintln!(
                    "wm: input captured; {} releases",
                    state.host.capture.host_key.name
                );
            }
            // The host moved keyboard focus elsewhere.
            inhibitor::Event::Inactive => {
                let position = state
                    .host
                    .logical_pointer(state.outputs[0].transform, (state.w, state.h));
                state.host.capture.release(position);
            }
            _ => {}
        }
    }
}

impl Dispatch<locked::ZwpLockedPointerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &locked::ZwpLockedPointerV1,
        event: locked::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            locked::Event::Locked => {
                if let Some(grab) = &mut state.host.capture.grab {
                    grab.locked = true;
                }
            }
            // A oneshot lock that ends never comes back: end the whole capture.
            locked::Event::Unlocked => {
                let position = state
                    .host
                    .logical_pointer(state.outputs[0].transform, (state.w, state.h));
                state.host.capture.release(position);
            }
            _ => {}
        }
    }
}

impl Dispatch<relative::ZwpRelativePointerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &relative::ZwpRelativePointerV1,
        event: relative::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let relative::Event::RelativeMotion {
            utime_hi,
            utime_lo,
            dx,
            dy,
            ..
        } = event
        else {
            return;
        };

        // Before the lock the host still sends absolute motion.
        if !state.host.capture.locked() {
            return;
        }

        let micros = (u64::from(utime_hi) << 32) | u64::from(utime_lo);
        let time = (micros / MICROS_PER_MILLI) as u32;
        let transform = state.outputs[0].transform;
        let (dx, dy) = transform.point((dx, dy), (0.0, 0.0));
        let (x, y) = state.host.position;
        let scale = state.host.output_scale().factor();
        let x = (x + dx * scale).clamp(0.0, f64::from(state.w - 1));
        let y = (y + dy * scale).clamp(0.0, f64::from(state.h - 1));
        state.motion(time, x, y);
    }
}

delegate_noop!(State: ignore inhibit_manager::ZwpKeyboardShortcutsInhibitManagerV1);
delegate_noop!(State: ignore constraints::ZwpPointerConstraintsV1);
delegate_noop!(State: ignore relative_manager::ZwpRelativePointerManagerV1);
