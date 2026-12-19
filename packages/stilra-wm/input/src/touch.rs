//! Wayland touch sequences. Each contact keeps its down surface until up.

use wayland_server::{
    Resource,
    protocol::{wl_surface::WlSurface, wl_touch::WlTouch},
};

struct Contact {
    device: usize,
    slot: u32,
    id: i32,
    surface: WlSurface,
}

pub struct Touch {
    object: WlTouch,
    contacts: Vec<Contact>,
    next_id: i32,
    pending: bool,
}

impl Touch {
    pub fn new(object: WlTouch) -> Self {
        Self {
            object,
            contacts: Vec::new(),
            next_id: 0,
            pending: false,
        }
    }

    fn cancel(&mut self) {
        if self.pending || !self.contacts.is_empty() {
            self.object.cancel();
            self.contacts.clear();
            self.pending = false;
        }
    }
}

/// Whether any bound `wl_touch` belongs to the client of `surface`.
pub fn serves(touches: &[Touch], surface: &WlSurface) -> bool {
    touches
        .iter()
        .any(|touch| touch.object.id().same_client_as(&surface.id()))
}

/// Ends the frame of every touch that sent events since the last one.
pub fn frame(touches: &mut [Touch]) {
    for touch in touches {
        if std::mem::take(&mut touch.pending) {
            touch.object.frame();
        }
    }
}

/// A new contact on `surface` at surface-local `(x, y)`.
pub fn down(
    touches: &mut [Touch],
    (device, slot): (usize, u32),
    serial: u32,
    time: u32,
    surface: &WlSurface,
    (x, y): (f64, f64),
) {
    if touches.iter().any(|touch| {
        touch
            .contacts
            .iter()
            .any(|c| c.device == device && c.slot == slot)
    }) {
        return;
    }

    for touch in touches {
        if !touch.object.id().same_client_as(&surface.id()) {
            continue;
        }

        let id = touch.next_id;
        touch.next_id = id.wrapping_add(1);
        touch.object.down(serial, time, surface, id, x, y);
        touch.contacts.push(Contact {
            device,
            slot,
            id,
            surface: surface.clone(),
        });
        touch.pending = true;
    }
}

/// Moves a contact; `locate` maps its down surface to the surface-local point,
/// or `None` when that surface is gone, which cancels the sequence.
pub fn motion(
    touches: &mut [Touch],
    (device, slot): (usize, u32),
    time: u32,
    locate: impl Fn(&WlSurface) -> Option<(f64, f64)>,
) {
    for touch in touches {
        // perf-ok: small bounded `contacts`; linear scan beats building an index
        let Some(contact) = touch
            // perf-ok: small bounded `contacts`; linear scan beats building an index
            .contacts
            .iter()
            .find(|c| c.device == device && c.slot == slot)
        else {
            continue;
        };
        let Some((x, y)) = locate(&contact.surface) else {
            touch.cancel();
            continue;
        };

        touch.object.motion(time, contact.id, x, y);
        touch.pending = true;
    }
}

pub fn up(touches: &mut [Touch], (device, slot): (usize, u32), serial: u32, time: u32) {
    for touch in touches {
        // perf-ok: small bounded `contacts`; linear scan beats building an index
        if let Some(index) = touch
            // perf-ok: small bounded `contacts`; linear scan beats building an index
            .contacts
            .iter()
            .position(|c| c.device == device && c.slot == slot)
        {
            let contact = touch.contacts.swap_remove(index);
            touch.object.up(serial, time, contact.id);
            touch.pending = true;
        }
    }
}

pub fn cancel_device(touches: &mut [Touch], device: usize) {
    for touch in touches {
        // perf-ok: small fixed list (active touch points)
        if touch.contacts.iter().any(|c| c.device == device) {
            touch.cancel();
        }
    }
}

pub fn cancel_all(touches: &mut [Touch]) {
    for touch in touches {
        touch.cancel();
    }
}

/// Cancels sequences whose surface died and drops destroyed `wl_touch` objects.
pub fn cleanup(touches: &mut Vec<Touch>) {
    touches.retain_mut(|touch| {
        if touch.contacts.iter().any(|c| !c.surface.is_alive()) {
            touch.cancel();
        }

        touch.object.is_alive()
    });
}
