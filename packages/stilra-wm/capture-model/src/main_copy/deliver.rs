//! Fill a session's captured frame on the main thread, or hand it to the worker.

use super::{Delivery, copy_here, fail, trace_format, trace_idle};
use crate::{
    CaptureEvent, Failed, Session, cursor,
    handoff::{self},
};
use ext::ext_image_copy_capture_frame_v1::FailureReason;
use std::os::fd::AsFd;
use wayland_protocols::ext::image_copy_capture::v1::server as ext;
use wayland_server::Resource;
use wm_capture::{content::Content, damage::FrameDamage, jobs::TOKEN, target::Refused};
use wm_trace_model::Event;

/// Fill the session's captured frame if it has damage. `Err` means the session must stop.
#[inline]
pub fn deliver(session: &mut Session, delivery: Delivery<'_>) -> Result<(), Failed> {
    if session.fence.is_some() || session.held || session.copying.is_some() {
        return Ok(());
    }

    let Some(frame) = &mut session.frame else {
        return Ok(());
    };

    if !frame.captured || !frame.object.is_alive() {
        return Ok(());
    }

    let Some(buffer) = frame.buffer.clone().filter(Resource::is_alive) else {
        fail(session, FailureReason::Unknown);
        return Ok(());
    };

    let crop = frame.crop;
    let wait_for_damage = frame.wait_for_damage;

    // The pointer image changed size after the frame was created: the client
    // reallocates from the new constraints.
    if session.content == Content::Cursor && crop != delivery.bounds {
        fail(session, FailureReason::BufferConstraints);
        return Ok(());
    }

    let index = match session.slot(&buffer, crop) {
        Ok(index) => index,
        Err(Refused::Constraints) => {
            fail(session, FailureReason::BufferConstraints);
            return Ok(());
        }
        Err(Refused::Unusable) => {
            fail(session, FailureReason::Unknown);
            return Ok(());
        }
    };

    trace_format(session, index, delivery.bounds, delivery.trace);

    let mut delivery = delivery;

    // Masked frames write zeros, black in XRGB2101010 too: no PQ source needed.
    if session.slots[index].hdr && !delivery.masked && delivery.use_hdr().is_none() {
        fail(session, FailureReason::BufferConstraints);
        return Ok(());
    }

    // The sprite as this buffer shows it: clipped to the crop, hotspot at its origin.
    let cursor = delivery.cursor.clone().map(|placed| {
        let clipped = placed.sprite.clip(crop);
        cursor::Draw { placed, clipped }
    });
    let draw = cursor.filter(|draw| !draw.clipped.is_empty());
    let wanted = draw.as_ref().map(cursor::Draw::drawn);

    let mut damage = if wait_for_damage {
        let mut damage = session.slots[index].damage;

        // Client damage is clipped to the output; a cursor sprite is smaller.
        if let Some(frame) = &session.frame {
            damage.merge(&frame.damage, crop);
        }

        damage
    } else {
        FrameDamage::full(crop)
    };

    if let Some(overlay) = delivery.overlay {
        overlay.expand(&mut damage);
    }

    cursor::track(&mut damage, session.slots[index].cursor, wanted);
    let damage = damage.within(crop);

    if damage.is_empty() {
        trace_idle(session, delivery.trace);

        if let Some(lender) = delivery.lender {
            handoff::defer_page_release(session, lender, delivery.poll);
        }

        return Ok(());
    }

    let target = &session.slots[index].target;

    match target.busy() {
        Ok(None) => {}
        Ok(Some(fence)) => {
            delivery
                .poll
                .watch(fence.as_fd(), TOKEN)
                .map_err(|_| Failed)?;
            session.fence = Some(fence);
            delivery
                .trace
                .push(Event::Capture(CaptureEvent::Busy { id: session.id }));
            return Ok(());
        }
        Err(_) => {
            fail(session, FailureReason::Unknown);
            return Ok(());
        }
    }

    let job = handoff::Job {
        index,
        damage,
        masked: delivery.masked,
        draw,
        stride: delivery.source.stride,
        shown_ns: delivery.shown_ns,
        prepare_ns: delivery.prepare_ns,
    };

    match delivery.lender {
        Some(lender) if delivery.overlay.is_none() || delivery.masked => {
            handoff::submit(session, job, lender, delivery.poll)
        }
        _ => copy_here(session, &job, delivery),
    }
}
