//! Key delivery: to the focused client, or along pass routes (`global-keys`,
//! `exclusive-keys`) to the app a rule names, press and matching release.

use wayland_server::protocol::{wl_keyboard::KeyState, wl_surface::WlSurface};
use wm_core::{config::Combo, trace::Detail};

use crate::keyboard::{KeyLane, Recipient};
use crate::{InputContext, InputSink, InputSurface};

/// A key and its modifier context before the seat applied this transition.
/// The seat holds the resulting state; queued delivery retains both snapshots.
#[derive(Clone, Copy)]
pub struct KeyEvent {
    pub time: u32,
    pub key: u32,
    pub down: bool,
    pub before: [u32; 4],
}

impl KeyEvent {
    pub fn new((time, key, down): (u32, u32, bool), before: [u32; 4]) -> Self {
        Self {
            time,
            key,
            down,
            before,
        }
    }
}

/// Immediate delivery and focus-ticket deferral are separate outcomes: a
/// coalesced or consumed edge can still need a modifier-only synchronization.
pub struct Delivery {
    pub delivered: bool,
    pub held: bool,
}

/// Sends `key` to keyboards of the focused client unless the Xwayland focus
/// handover holds it. Releases return only to keyboards recording that lane's
/// press. Reports immediate delivery separately from a held focus ticket.
pub fn deliver_key<H, S: InputSurface, D: Detail>(
    ctx: InputContext<'_, H, S, D>,
    sink: &mut impl InputSink,
    event: KeyEvent,
    lane: KeyLane,
    id: wm_core::trace::InputId,
    dispatch: Option<&stilra_trace::profile::Span>,
) -> Delivery {
    let KeyEvent {
        time, key, down, ..
    } = event;
    *ctx.serial = ctx.serial.wrapping_add(1);
    let serial = *ctx.serial;
    let held = sink.hold_xkey(serial, event, lane, ctx.seat.mods);
    let mut delivered = false;

    for keyboard in &mut ctx.seat.keyboards {
        let focused = ctx.focused.is_some_and(|s| keyboard.serves(s));
        // Queued X keys acquire delivery evidence only when replayed. A
        // cancelled handover must not leave a press that no client received.
        if held && focused {
            continue;
        }
        if !keyboard.focused_edge(key, down, lane, ctx.focused) {
            continue;
        }

        let state = if down {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        keyboard.object.key(serial, time, key, state);
        delivered = true;
        stilra_trace::profile::instant!(
            "key-delivery-surface",
            [
                ctx.focused
                    // perf-ok: small fixed list (keyboards, one lookup each)
                    .and_then(|focused| ctx.surfaces.iter().find(|s| s.obj() == focused))
                    .map_or(0, |surface| u64::from(surface.id())),
                id.value(),
                u64::from(serial),
                dispatch.map_or(0, stilra_trace::profile::Span::timestamp_ns),
            ]
        );

        #[cfg(feature = "input-trace")]
        if down {
            ctx.trace.keyboard_queued(id);
        }
    }

    Delivery { delivered, held }
}

/// Completes an acknowledged X handover through the same delivered-press tracker.
pub fn replay_key<H, S: InputSurface, D: Detail>(
    ctx: InputContext<'_, H, S, D>,
    event: KeyEvent,
    lane: KeyLane,
    (serial, mods): (u32, [u32; 4]),
) -> bool {
    let KeyEvent {
        time,
        key,
        down,
        before,
    } = event;
    let mut delivered = false;
    for keyboard in &mut ctx.seat.keyboards {
        if !ctx.focused.is_some_and(|surface| keyboard.serves(surface)) {
            continue;
        }
        if keyboard.focused_edge(key, down, lane, ctx.focused) {
            crate::keyboard::send_modifiers(&keyboard.object, serial, before);
            keyboard.object.key(
                serial,
                time,
                key,
                if down {
                    KeyState::Pressed
                } else {
                    KeyState::Released
                },
            );
            delivered = true;
        }
        crate::keyboard::send_modifiers(&keyboard.object, serial, mods);
    }
    delivered
}

/// Releases `key` at whichever surface its pass press went to.
pub fn release_pass<H, S, D: Detail>(
    ctx: InputContext<'_, H, S, D>,
    time: u32,
    key: u32,
    before: [u32; 4],
) {
    *ctx.serial = ctx.serial.wrapping_add(1);

    for k in &mut ctx.seat.keyboards {
        if let Some(id) = k.release_recipient(key, ctx.focused) {
            k.deliver(
                (id, ctx.focused),
                (before, ctx.seat.mods),
                *ctx.serial,
                (time, key, KeyState::Released),
                ctx.trace,
            );
        }
    }
}

/// Sends a pass press of `combo` to the surface whose rule claims it, else
/// (unless `exclusive`) to the focused one. Returns the focused surface when a
/// keyboard of its client took the press, for the drag-and-drop grab.
pub fn pass_press<H, S: InputSurface, D: Detail>(
    ctx: InputContext<'_, H, S, D>,
    time: u32,
    combo: Combo,
    exclusive: bool,
    before: [u32; 4],
) -> Option<WlSurface> {
    *ctx.serial = ctx.serial.wrapping_add(1);
    let mut grab = None;

    for k in &mut ctx.seat.keyboards {
        let focused = ctx.focused.filter(|s| k.serves(s));
        // perf-ok: small fixed list (keyboards, one lookup each)
        let target = ctx.surfaces.iter().find(|s| {
            s.mapped()
                && (s.xwindow().is_none() || Some(s.obj()) == focused)
                && s.pass_combos().binary_search(&combo).is_ok()
                && k.serves(s.obj())
        });
        let id = target.map(InputSurface::id).or_else(|| {
            if exclusive {
                return None;
            }

            let f = focused?;
            ctx.surfaces
                .iter()
                .find(|s| s.obj() == f)
                .map(InputSurface::id)
        });

        if let Some(id) = id {
            if let Some(surface) = focused {
                k.recipients.as_mut().unwrap()[combo.key as usize] = Recipient::Focused(id);
                if !k.focused_edge(combo.key, true, KeyLane::Seat, ctx.focused) {
                    continue;
                }
                grab = Some(surface.clone());
            } else {
                k.recipients.as_mut().unwrap()[combo.key as usize] = Recipient::Explicit(id);
            }
            k.deliver(
                (id, ctx.focused),
                (before, ctx.seat.mods),
                *ctx.serial,
                (time, combo.key, KeyState::Pressed),
                ctx.trace,
            );
        }
    }

    grab
}
