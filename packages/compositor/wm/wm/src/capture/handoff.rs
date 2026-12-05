//! Output capture copies on the capture worker: submit after compose, finish on completion.
//!
//! The main thread opens CPU access and hands the worker a frame lease and
//! the client buffer; the worker copies and draws the cursor. On completion
//! the main thread closes access and sends `ready`. Damage arriving meanwhile
//! collects in the slots, so the next frame copies the newest content.

use super::{
    CaptureEvent, Session,
    copy::{self, Source},
    cursor,
    damage::FrameDamage,
    jobs::{Finished, Jobs, Outcome, Owner},
    main_copy::fail,
    session::InFlight,
};

use crate::{
    state::PixelStorage,
    trace::{Event, Trace},
};

use ext::ext_image_copy_capture_frame_v1::FailureReason;
use stilra_sys::{event::Poll, time::monotonic_ns};
use wayland_protocols::ext::image_copy_capture::v1::server as ext;
use wm_core::layout::Rect;

/// What lets a delivery run on the worker: the queue and the pixels to lend.
pub(super) struct Lender<'a> {
    pub(super) jobs: &'a mut Jobs,
    /// The composed frame, a toplevel's buffer or a window's staging image.
    pub(super) frame: &'a PixelStorage,
    /// Byte offset of the copy's source origin in `frame`.
    pub(super) offset: usize,
}

/// One output or window copy, decided on the main thread.
pub(super) struct Job {
    pub(super) index: usize,
    pub(super) damage: FrameDamage,
    /// Write black without borrowing the window pixels.
    pub(super) masked: bool,
    /// Cursor image and the part of it inside the buffer.
    pub(super) draw: Option<cursor::Draw>,
    pub(super) stride: usize,
    pub(super) composed_ns: u64,
    /// Main-thread time spent preparing the source (window composite).
    pub(super) prepare_ns: u64,
}

/// The stream has no damage to deliver: the worker drops wm's resident pages
/// of every client buffer it wrote since the last idle. Once per idle spell,
/// off the main thread; a later copy faults in only the pages it writes.
pub(super) fn release_idle_pages(session: &mut Session, lender: Lender<'_>, poll: &Poll) {
    let written: Vec<_> = session
        .slots
        .iter_mut()
        .filter_map(|slot| std::mem::take(&mut slot.resident).then(|| slot.target.clone()))
        .collect();

    if written.is_empty() {
        return;
    }

    let discard = move || {
        for target in &written {
            target.discard_pages();
        }

        Ok(())
    };

    // A worker that cannot start leaves the pages resident, nothing else.
    drop(lender.jobs.spawn(poll, Owner::Release, discard));
}

/// Start `job` on the worker. `Err` means the session must stop.
pub(super) fn submit(
    session: &mut Session,
    job: Job,
    lender: Lender<'_>,
    poll: &Poll,
) -> Result<(), ()> {
    let start = monotonic_ns();
    let slot = &mut session.slots[job.index];

    if slot.target.begin().is_err() {
        fail(session, FailureReason::Unknown);
        return Ok(());
    }

    let target = slot.target.clone();
    let lease = (!job.masked).then(|| lender.frame.lend());
    let offset = lender.offset;
    let protected = std::mem::take(&mut session.protect);
    let Job {
        index,
        damage,
        masked: _,
        draw,
        stride,
        composed_ns,
        prepare_ns,
    } = job;

    let drawn = draw.as_ref().map(cursor::Draw::drawn);

    // Damage arriving during the copy belongs to the next frame.
    slot.damage.clear();
    slot.resident = true;

    let copy = move || {
        let Some(lease) = lease else {
            return target.guarded(|| super::overlay::black(&target, damage.rects()));
        };

        let source = Source {
            frame: &lease.bytes()[offset..],
            stride,
            pool: None,
            lease: (!protected).then_some(&lease),
        };

        target.guarded(|| {
            copy::run(&source, damage.rects(), &target, 0)?;

            match &draw {
                Some(draw) => cursor::draw(&source, &target, draw),
                None => Ok(()),
            }
        })
    };

    lender
        .jobs
        .spawn(poll, Owner::Session(session.id), copy)
        .map_err(|_| ())?;

    session.copying = Some(InFlight {
        masked: false,
        index,
        damage,
        cursor: drawn,
        composed_ns,
        submit_ns: monotonic_ns() - start + prepare_ns,
    });

    Ok(())
}

/// Finish the session's worker copy. `Err` means the session must stop: the
/// copy failed, typically because the client truncated its buffer.
pub(super) fn finish(session: &mut Session, done: &Finished, trace: &mut Trace) -> Result<(), ()> {
    let Some(copy) = session.copying.take() else {
        return Ok(());
    };

    let start = monotonic_ns();
    let index = copy.index;
    let ended = session.slots[index].target.end();

    if copy.masked && ended.is_ok() && matches!(done.outcome, Outcome::Copied) {
        for rect in copy.damage.rects() {
            session.slots[index].damage.add(*rect);
        }

        return Ok(());
    }

    match done.outcome {
        Outcome::Copied if ended.is_ok() => {}
        Outcome::Revoked => {
            // A newer frame replaced the one being copied: copy it next, to the end.
            for rect in copy.damage.rects() {
                session.slots[index].damage.add(*rect);
            }

            session.protect = true;
            return Ok(());
        }
        _ => {
            // The buffer may be truncated; a new frame maps it afresh or refuses it.
            session.slots.remove(index);
            fail(session, FailureReason::Unknown);
            return Err(());
        }
    }

    session.slots[index].cursor = copy.cursor;
    session.seq += 1;
    session.slots[index].used = session.seq;

    let crop = session.slots[index].crop;

    if let Some(frame) = session.frame.take() {
        let origin = Rect::new(crop.x, crop.y, 0, 0);
        let report = frame.wait_for_damage;

        if frame.object.is_alive() {
            frame
                .object
                .ready(&copy.damage, origin, report, copy.composed_ns);
        }
    }

    trace.push(Event::Capture(CaptureEvent::Frame {
        id: session.id,
        seq: session.seq,
        rects: copy.damage.rects().len(),
        width: crop.w,
        height: crop.h,
        copy_ns: copy.submit_ns + (monotonic_ns() - start),
        worker_ns: done.worker_ns,
    }));

    Ok(())
}
