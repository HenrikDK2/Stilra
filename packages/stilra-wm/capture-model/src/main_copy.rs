//! Main-thread frame copy and the session bookkeeping around a delivery.

mod deliver;
pub use deliver::deliver;

use super::{
    CaptureEvent, Session, copy,
    copy::Source,
    cursor,
    handoff::{self, Lender},
    overlay::{self, Overlay},
    session::Residency,
};
use crate::Failed;

use stilra_sys::event::Poll;
use wm_trace_model::{Event, Trace};

use ext::ext_image_copy_capture_frame_v1::FailureReason;
use wayland_protocols::ext::image_copy_capture::v1::server as ext;
use wm_core_api::layout::Rect;

/// Copy on the main thread: cursor sessions and copies drawing excluded content.
pub fn copy_here(
    session: &mut Session,
    job: &handoff::Job,
    mut delivery: Delivery<'_>,
) -> Result<(), Failed> {
    if session.release_at.is_some()
        && let Some(lender) = delivery.lender.as_mut()
    {
        handoff::release_idle_pages(session, lender.jobs, delivery.poll);
    }

    let index = job.index;
    let damage = &job.damage;
    let target = &session.slots[index].target;
    let start = stilra_sys::time::monotonic_ns();

    let copied = match delivery.overlay {
        _ if delivery.masked => copy::run_then(delivery.source, &[], target, |target| {
            overlay::black(target, damage.rects())
        }),
        Some(overlay) => {
            copy::run_redacted(delivery.source, damage.rects(), overlay, target, |target| {
                match &job.draw {
                    // Blend over the already-redacted target, never the unredacted source frame.
                    Some(draw) => super::stream_cursor::draw_in_slot(
                        target,
                        session.slots[index].crop,
                        damage,
                        draw,
                    ),
                    None => Ok(()),
                }
            })
        }
        None => copy::run_then(
            delivery.source,
            damage.rects(),
            target,
            |target| match &job.draw {
                Some(draw) => cursor::draw(delivery.source, target, draw),
                None => Ok(()),
            },
        ),
    };

    if copied.is_err() {
        fail(session, FailureReason::Unknown);
        return Ok(());
    }

    let copy_ns = stilra_sys::time::monotonic_ns() - start + delivery.prepare_ns;
    let slot = &mut session.slots[index];
    let crop = slot.crop;
    slot.cursor = job.draw.as_ref().map(cursor::Draw::drawn);

    if slot.resident != Residency::Empty {
        slot.resident = Residency::Mixed;
    }

    session.seq += 1;
    session.mark_used(index);

    if let Some(frame) = session.frame.take() {
        let origin = Rect::new(crop.x, crop.y, 0, 0);
        let report = frame.wait_for_damage;
        let time = session.report_time(delivery.shown_ns);
        frame.object.ready(damage, origin, report, time);
    }

    delivery.trace.push(Event::Capture(CaptureEvent::Frame {
        id: session.id,
        seq: session.seq,
        rects: damage.rects().len(),
        width: crop.w,
        height: crop.h,
        copy_ns,
        worker_ns: 0,
    }));

    Ok(())
}

pub fn trace_format(session: &mut Session, index: usize, bounds: Rect, trace: &mut Trace) {
    let slot = &session.slots[index];
    let kind = slot.target.kind();
    let fourcc = if slot.hdr {
        *b"XR30"
    } else {
        session.content.fourcc()
    };

    if session.format.replace((kind, fourcc)) == Some((kind, fourcc)) {
        return;
    }

    trace.push(Event::Capture(CaptureEvent::Format {
        id: session.id,
        kind,
        fourcc,
        width: bounds.w,
        height: bounds.h,
    }));
}

pub fn trace_idle(session: &mut Session, trace: &mut Trace) {
    let Some(frame) = &mut session.frame else {
        return;
    };

    if !frame.idle_traced {
        frame.idle_traced = true;
        trace.push(Event::Capture(CaptureEvent::Idle { id: session.id }));
    }
}

pub fn fail(session: &mut Session, reason: FailureReason) {
    if let Some(frame) = session.frame.take() {
        frame.object.fail(reason);
    }
}
/// Main-loop context one session needs to deliver a frame.
pub struct Delivery<'a> {
    pub source: &'a Source<'a>,
    pub bounds: Rect,
    /// Where the embedded cursor sprite goes, in source coordinates, unclipped;
    /// `None` without it.
    pub cursor: Option<cursor::Placed>,
    /// Excluded content drawn over the copy; `None` without exclusions.
    pub overlay: Option<&'a Overlay<'a>>,
    /// Fill the damaged pixels with black without reading the source.
    pub masked: bool,
    /// The presentation time to report.
    pub shown_ns: u64,
    /// Time spent preparing the source image (window composite), reported with the copy.
    pub prepare_ns: u64,
    pub trace: &'a mut Trace,
    pub poll: &'a Poll,
    /// Hands the copy to the capture worker; `None` copies here.
    pub lender: Option<Lender<'a>>,
    /// The output's PQ pixels for XRGB2101010 buffers; `None` when unavailable.
    pub hdr: Option<&'a Source<'a>>,
}

impl<'a> Delivery<'a> {
    /// XRGB2101010 receives PQ pixels without a sprite, overlay or worker copy.
    #[inline]
    pub fn use_hdr(&mut self) -> Option<()> {
        self.source = self.hdr?;
        self.cursor = None;
        self.overlay = None;
        self.lender = None;

        Some(())
    }
}
