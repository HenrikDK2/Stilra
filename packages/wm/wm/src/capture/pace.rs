//! Share frame delivery: fill armed ring slots from the composed frame.
//!
//! Pacing is the portal's. wm fills the oldest armed slot as soon as it has
//! damage: at once when armed with damage pending, else after the next compose
//! that damages the source. One frame per stream per loop pass, no timers, and
//! static content costs nothing beyond one check per armed stream.

use super::{
    CaptureEvent, StopReason, copy,
    damage::FrameDamage,
    scale,
    source::Desktop,
    stream::{Placement, Stream},
};

use crate::{
    handlers::share::negotiate, handlers::share::protocol::wm_share_session_v1::State as Shown,
    state::State, trace::Event,
};

use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Letterbox bars around fitted content.
const BARS: [u8; 4] = [0, 0, 0, 0xFF];

/// Placeholder cards until the designed cards land; BGRx.
const PAUSED_CARD: [u8; 4] = [0x40, 0x40, 0x40, 0xFF];
const PRIVATE_CARD: [u8; 4] = [0x20, 0x20, 0x20, 0xFF];
const CLOSED_CARD: [u8; 4] = [0x10, 0x10, 0x10, 0xFF];

impl State {
    /// Fill armed share slots. Runs from `flush_capture`, once the composed frame is complete.
    pub(crate) fn flush_streams(&mut self) {
        if self.capture.streams.is_empty() {
            return;
        }

        self.follow_sources();
        self.sync_stream_states();

        let stride = self.w as usize * BYTES_PER_PIXEL;
        let mut failed = Vec::new();

        for stream in &mut self.capture.streams {
            let delivery = Delivery {
                frame: &self.frame,
                stride,
                pool: self.pixel_pool.as_ref(),
                composed_ns: self.capture.composed_ns,
            };

            match deliver(stream, &delivery) {
                Ok(Some(event)) => self.trace.push(Event::Capture(event)),
                Ok(None) => {}
                Err(()) => failed.push(stream.id),
            }
        }

        for id in failed {
            self.stop_stream(id, StopReason::Error);
        }
    }

    /// Re-resolve pinned regions, which move with their toplevel.
    fn follow_sources(&mut self) {
        let desktop = Desktop {
            width: self.w,
            height: self.h,
            surfaces: &self.surfaces,
        };

        let keepalive_ms = self.share.settings.keepalive_ms;

        for stream in &mut self.capture.streams {
            if stream.source.content().pinned() {
                let resolved = stream.source.resolve(&desktop);
                stream.update(resolved);
            }

            // The old pool keeps working, cropped, until the portal replaces it.
            if stream.outgrown() && !stream.renegotiated {
                stream.renegotiated = true;
                negotiate(stream, keepalive_ms);
            }
        }
    }

    /// Send `state` where the effective state changed; the next frame shows it.
    pub(crate) fn sync_stream_states(&mut self) {
        let private = self.capture.private;

        for stream in &mut self.capture.streams {
            let effective = stream.effective(private);

            if effective != stream.shown {
                stream.shown = effective;
                stream.object.state(effective);
                stream.damage_all();
            }
        }
    }
}

/// What one stream's delivery reads.
struct Delivery<'a> {
    frame: &'a [u8],
    stride: usize,
    pool: Option<&'a stilra_sys::pool::Pool>,
    composed_ns: u64,
}

/// Fill the stream's oldest armed slot if it has damage; returns the trace event.
fn deliver(stream: &mut Stream, delivery: &Delivery<'_>) -> Result<Option<CaptureEvent>, ()> {
    let Some(ring) = &stream.ring else {
        return Ok(None);
    };

    let Some(index) = ring.oldest_armed() else {
        return Ok(None);
    };

    let damage = ring.slots[index].damage;

    // A slot that missed frames shown through other slots waits for real damage.
    if damage.is_empty() || !ring.has_fresh_damage() {
        let first = !std::mem::replace(&mut stream.idle_traced, true);
        let event = (first && stream.traced()).then_some(CaptureEvent::Idle { id: stream.id });
        return Ok(event);
    }

    let start = stilra_sys::time::monotonic_ns();
    write(stream, index, &damage, delivery)?;
    let copy_ns = stilra_sys::time::monotonic_ns() - start;

    let crop = stream.crop();
    let pool = stream.pool.as_ref().ok_or(())?;

    for rect in damage.rects() {
        pool.damage(rect.x as u32, rect.y as u32, rect.w as u32, rect.h as u32);
    }

    stream.seq = stream.seq.wrapping_add(1);
    let pts = delivery.composed_ns;
    pool.ready(
        index as u32,
        crop.x as u32,
        crop.y as u32,
        crop.w as u32,
        crop.h as u32,
        (pts >> 32) as u32,
        pts as u32,
        stream.seq,
    );

    if let Some(ring) = &mut stream.ring {
        ring.written(index);
    }

    stream.idle_traced = false;

    let event = stream.traced().then_some(CaptureEvent::Frame {
        id: stream.id,
        seq: u64::from(stream.seq),
        rects: damage.rects().len(),
        width: crop.w,
        height: crop.h,
        copy_ns,
    });

    Ok(event)
}

/// Write every damaged rectangle of slot `index`: content, letterbox bars or the state card.
fn write(
    stream: &mut Stream,
    index: usize,
    damage: &FrameDamage,
    delivery: &Delivery<'_>,
) -> Result<(), ()> {
    let card = match stream.shown {
        Shown::Live => None,
        Shown::Paused => Some(PAUSED_CARD),
        Shown::Private => Some(PRIVATE_CARD),
        _ => Some(CLOSED_CARD),
    };

    let placement = stream.placement;
    let ring = stream.ring.as_mut().ok_or(())?;
    let stride = ring.stride;
    let target = &mut ring.slots[index].target;

    for rect in damage.rects() {
        let (Some(placement), None) = (placement, card) else {
            scale::fill(target, stride, *rect, card.unwrap_or(BARS)).map_err(|_| ())?;
            continue;
        };

        for bar in outside(*rect, placement.content) {
            scale::fill(target, stride, bar, BARS).map_err(|_| ())?;
        }

        let inside = rect.clip(placement.content);

        if inside.w <= 0 || inside.h <= 0 {
            continue;
        }

        copy_content(&placement, inside, target, stride, &stream.scaler, delivery)?;
    }

    Ok(())
}

/// Copy or box-filter the content part `inside` (slot pixels) of a damaged rectangle.
fn copy_content(
    placement: &Placement,
    inside: Rect,
    target: &mut super::target::Target,
    stride: usize,
    scaler: &scale::Scaler,
    delivery: &Delivery<'_>,
) -> Result<(), ()> {
    let source = placement.source;
    let content = placement.content;

    // Content-local rectangle; the frame slice starts at the source origin and the
    // target offset at the content origin, so both sides index from (0, 0).
    let local = Rect::new(
        inside.x - content.x,
        inside.y - content.y,
        inside.w,
        inside.h,
    );
    let frame_start = source.y as usize * delivery.stride + source.x as usize * BYTES_PER_PIXEL;
    let frame = &delivery.frame[frame_start..];
    let offset = content.y as usize * stride + content.x as usize * BYTES_PER_PIXEL;

    if (source.w, source.h) == (content.w, content.h) {
        target.set_offset(offset);
        let copied = copy::run(
            &copy::Source {
                frame,
                stride: delivery.stride,
                pool: delivery.pool,
            },
            &[local],
            target,
        );
        target.set_offset(0);

        return copied.map_err(|_| ());
    }

    let source = scale::Source {
        frame,
        stride: delivery.stride,
        pool: delivery.pool,
    };

    scale::run(&source, scaler, local, target, offset, stride).map_err(|_| ())
}

/// Parts of `rect` outside `content`: up to four bars (above, below, left, right).
fn outside(rect: Rect, content: Rect) -> impl Iterator<Item = Rect> {
    let right = rect.x + rect.w;
    let bottom = rect.y + rect.h;
    let content_right = content.x + content.w;
    let content_bottom = content.y + content.h;
    let middle_top = rect.y.max(content.y);
    let middle_bottom = bottom.min(content_bottom);

    [
        Rect::new(rect.x, rect.y, rect.w, content.y.min(bottom) - rect.y),
        Rect::new(
            rect.x,
            content_bottom.max(rect.y),
            rect.w,
            bottom - content_bottom.max(rect.y),
        ),
        Rect::new(
            rect.x,
            middle_top,
            content.x.min(right) - rect.x,
            middle_bottom - middle_top,
        ),
        Rect::new(
            content_right.max(rect.x),
            middle_top,
            right - content_right.max(rect.x),
            middle_bottom - middle_top,
        ),
    ]
    .into_iter()
    .filter(|bar| bar.w > 0 && bar.h > 0)
}
