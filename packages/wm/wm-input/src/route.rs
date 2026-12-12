//! Key delivery: to the focused client, or along pass routes (`global-keys`,
//! `exclusive-keys`) to the app a rule names, press and matching release.

use wayland_server::protocol::{wl_keyboard::KeyState, wl_surface::WlSurface};
use wm_core::{config::Combo, trace::Detail};

use crate::{InputContext, InputSink, InputSurface};

/// Sends `key` to keyboards of the focused client unless the Xwayland focus
/// handover holds it. Returns whether it was held.
pub fn deliver_key<H, S: InputSurface, D: Detail>(
    ctx: InputContext<'_, H, S, D>,
    sink: &mut impl InputSink,
    (time, key, down): (u32, u32, bool),
    id: wm_core::trace::InputId,
    dispatch: Option<&stilra_trace::profile::Span>,
) -> bool {
    let i = key as usize;
    *ctx.serial = ctx.serial.wrapping_add(1);
    let serial = *ctx.serial;
    let held = sink.hold_xkey(serial, time, key, down, ctx.seat.mods);

    for keyboard in &mut ctx.seat.keyboards {
        let mask = 1u64 << (i % 64);
        keyboard.focused_presses[i / 64] &= !mask;

        if !ctx.focused.is_some_and(|s| keyboard.serves(s)) {
            continue;
        }

        if down {
            keyboard.focused_presses[i / 64] |= mask;
        }

        if held {
            continue;
        }

        let state = if down {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        keyboard.object.key(serial, time, key, state);
        stilra_trace::profile::instant!(
            "key-delivery-surface",
            [
                ctx.focused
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

    held
}

/// Releases `key` at whichever surface its pass press went to.
pub fn release_pass<H, S, D: Detail>(ctx: InputContext<'_, H, S, D>, time: u32, key: u32) {
    *ctx.serial = ctx.serial.wrapping_add(1);

    for k in &mut ctx.seat.keyboards {
        let Some(recipients) = &mut k.recipients else {
            continue;
        };

        let id = std::mem::take(&mut recipients[key as usize]);

        if id != 0 {
            k.deliver(
                (id, ctx.focused),
                ctx.seat.mods,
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
) -> Option<WlSurface> {
    *ctx.serial = ctx.serial.wrapping_add(1);
    let mut grab = None;

    for k in &mut ctx.seat.keyboards {
        let focused = ctx.focused.filter(|s| k.serves(s));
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
                grab = Some(surface.clone());
            }

            k.recipients.as_mut().unwrap()[combo.key as usize] = id;
            k.deliver(
                (id, ctx.focused),
                ctx.seat.mods,
                *ctx.serial,
                (time, combo.key, KeyState::Pressed),
                ctx.trace,
            );
        }
    }

    grab
}
