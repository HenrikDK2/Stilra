//! Output capture copies on the capture worker: submit after compose, finish on completion.
//!
//! The main thread opens CPU access and hands the worker a frame lease and
//! the client buffer; the worker copies and draws the cursor. On completion
//! the main thread closes access and sends `ready`. Damage arriving meanwhile
//! collects in the slots, so the next frame copies the newest content.

mod idle_pages;

pub(super) use idle_pages::{IdlePages, defer_page_release, release_idle_pages};

use super::{
    CaptureEvent, Kind, Session,
    copy::{self, Source},
    cursor,
    damage::FrameDamage,
    jobs::{Finished, Jobs, Outcome, Owner},
    main_copy::fail,
    session::{InFlight, Residency},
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
    pub(super) idle_pages: &'a mut IdlePages,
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
    pub(super) shown_ns: u64,
    /// Main-thread time spent preparing the source (window composite).
    pub(super) prepare_ns: u64,
}

/// Start `job` on the worker. `Err` means the session must stop.
pub(super) fn submit(
    session: &mut Session,
    job: Job,
    lender: Lender<'_>,
    poll: &Poll,
) -> Result<(), ()> {
    let start = monotonic_ns();
    let slot = &session.slots[job.index];

    if slot.target.begin().is_err() {
        fail(session, FailureReason::Unknown);
        return Ok(());
    }

    let target = slot.target.clone();

    let written = match (target.kind(), job.damage.rects(), &job.draw) {
        (Kind::Shm, [rect], None) => Residency::Rectangle(*rect),
        (Kind::Shm, _, _) => Residency::Mixed,
        _ => Residency::Empty,
    };

    // Keep only the pages that an identical copy would fault in again.
    if session.release_at.is_some()
        && (!matches!(written, Residency::Rectangle(_)) || slot.resident != written)
    {
        release_idle_pages(session, lender.jobs, poll);
    }

    let lease = (!job.masked).then(|| lender.frame.lend());
    let offset = lender.offset;
    let protected = std::mem::take(&mut session.protect);
    let Job {
        index,
        damage,
        masked: _,
        draw,
        stride,
        shown_ns,
        prepare_ns,
    } = job;

    let drawn = draw.as_ref().map(cursor::Draw::drawn);
    let frame = session.frame.as_ref().map(|frame| frame.object.clone());

    // Damage arriving during the copy belongs to the next frame.
    let slot = &mut session.slots[index];
    slot.damage.clear();
    slot.resident = match slot.resident {
        Residency::Empty => written,
        previous if previous == written => previous,
        _ => Residency::Mixed,
    };
    session.release_at = None;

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

    if lender
        .jobs
        .spawn(poll, Owner::Session(session.id), copy)
        .is_err()
    {
        let _ = session.slots[index].target.end();
        return Err(());
    }

    session.copying = Some(InFlight {
        frame,
        masked: false,
        index,
        damage,
        cursor: drawn,
        shown_ns,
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
    let Some(slot) = session.slots.get(index) else {
        fail(session, FailureReason::Unknown);
        return Err(());
    };

    let ended = slot.target.end();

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

    let matches_frame = copy.frame.as_ref().is_some_and(|expected| {
        session
            .frame
            .as_ref()
            .is_some_and(|frame| frame.object == *expected)
    });
    if matches_frame && let Some(frame) = session.frame.take() {
        let origin = Rect::new(crop.x, crop.y, 0, 0);
        let report = frame.wait_for_damage;

        if frame.object.is_alive() {
            let time = session.report_time(copy.shown_ns);
            frame.object.ready(&copy.damage, origin, report, time);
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
