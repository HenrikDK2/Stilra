//! Share frame delivery: fill armed ring slots from the composed frame.
//!
//! Pacing is the portal's. wm fills the oldest armed slot as soon as it has
//! damage: at once when armed with damage pending, else after the next compose
//! that damages the source. One frame per stream per loop pass, no timers, and
//! static content costs nothing beyond one check per armed stream.
//!
//! The write runs on the capture worker (`jobs.rs`); `ready` follows on
//! the main thread when it finishes. A stream has at most one write running.

mod copy;

#[cfg(feature = "unit-tests")]
mod tests;

use super::{
    StopReason,
    cursor::{self, Placed},
    exclude::Exclusions,
    hdr_stream::XR30,
    source::{Desktop, Resolved},
    stream::{MAX_STREAM_SIDE, Placement, Stream},
    stream_cursor::{self, Mode},
    window,
};

use crate::{
    state::{State, Surface},
    trace::Event,
};

use copy::{Delivery, deliver};
pub(super) use copy::{StreamCopy, finish};
use stilra_protocols::server::share::wm_share_session_v1::State as Shown;
use stilra_sys::memory::PixelLease;
use wm_core::{config::ExcludeMode, layout::Rect};
use wm_input::cursor::Cursor;

const BYTES_PER_PIXEL: usize = 4;

impl Stream {
    fn window_armed(&self) -> bool {
        self.copying.is_none()
            && self.fence.is_none()
            && self
                .ring
                .as_ref()
                .and_then(|ring| ring.oldest_armed())
                .is_some()
            && self.shown == Shown::Live
    }

    /// Whether the stream shows part of the desktop in `areas`. A window on no monitor and a
    /// source that is gone show none.
    fn shows_any(&self, areas: &[Rect], surfaces: &[crate::state::Surface]) -> bool {
        let shown = match (&self.window, self.resolved) {
            (Some(window), _) => {
                window::find(surfaces, window.key()).and_then(|root| surfaces[root].rect)
            }
            (None, Resolved::Area(area)) => Some(area),
            (None, Resolved::Gone) => None,
        };

        shown.is_some_and(|shown| areas.iter().any(|area| !area.clip(shown).is_empty()))
    }

    fn report_cursor(&mut self, pointer: Option<&Placed>) {
        if self.cursor.mode == Mode::Metadata {
            let pointer = slot_pointer(self.shown, self.placement, pointer, Mode::Metadata);
            let crop = self.crop();
            self.cursor.report(&self.object, pointer.as_ref(), crop);
        }
    }

    fn update_window_exclusion(&mut self, exclusion: Option<ExcludeMode>) {
        if exclusion != self.window_exclusion {
            self.window_exclusion = exclusion;

            if let Some(ring) = &mut self.ring {
                ring.damage_all();
            }
        }
    }

    fn shows_window_cursor(&self) -> bool {
        self.cursor.mode != Mode::Hidden
            && self.shown == Shown::Live
            && self.window_exclusion.is_none()
    }

    /// Resize-mode window streams advertise the new buffer geometry.
    fn resize_toplevel(&mut self, area: Rect) {
        let ((width, height), (original_width, original_height)) = self.scale;
        let scaled = |size, numerator, denominator| {
            (i64::from(size) * i64::from(numerator) / i64::from(denominator))
                .clamp(1, i64::from(MAX_STREAM_SIDE)) as i32
        };

        self.size = (
            scaled(area.w, width, original_width),
            scaled(area.h, height, original_height),
        );
        self.max = self.size;
    }
}

impl State {
    /// Fill armed share slots. Runs from `flush_capture`, once the composed frame is complete
    /// but for the `stale` areas; streams that show one of those wait.
    ///
    /// `pointer` is the pointer image on the output, for streams that show it.
    pub(crate) fn flush_streams(&mut self, pointer: Option<&Placed>, stale: &[Rect]) {
        if self.capture.streams.is_empty() {
            return;
        }

        self.follow_sources();
        self.sync_stream_states();

        let stride = self.w as usize * BYTES_PER_PIXEL;
        let pq = self.share_pq_pixels().cloned();
        let mut failed = Vec::new();
        let mut inline_bytes = copy::INLINE_BYTES;

        let mask = self.desktop_pixel();

        for index in 0..self.capture.streams.len() {
            let stream = &mut self.capture.streams[index];

            if !stale.is_empty() && stream.shows_any(stale, &self.surfaces) {
                continue;
            }

            let cursor = (self.pointer.hover.position, &self.pointer.cursor);
            let exclude = &self.capture.exclude;
            let Some(window) = window_frame(stream, &self.surfaces, exclude, cursor) else {
                continue;
            };
            let pointer = if stream.window.is_some() {
                window.pointer.as_ref()
            } else {
                pointer
            };
            stream.report_cursor(pointer);

            let (window_pixels, offset, frame_stride) = match window.pixels {
                Some((lease, offset, stride)) => (Some(lease), offset, stride),
                None => (None, 0, stride),
            };
            let covered = stream_covered(
                stream.window.is_none(),
                &self.capture.exclude.layout.covered,
            );
            let delivery = Delivery {
                frame: &self.frame,
                window_pixels,
                exclusion: window.exclusion,
                covered,
                mask,
                offset,
                pq: pq.as_ref().filter(|_| stream.pq_offered),
                stride: frame_stride,
                pointer,
                locked: self.session.lock.locked(),
                composed_ns: self.capture.times.pts(stream.window.is_some()),
                jobs: &mut self.capture.jobs,
                poll: &self.sync.poll,
            };

            match deliver(stream, delivery, &mut inline_bytes, &self.trace) {
                Ok(Some(event)) => self.trace.push(Event::Capture(event)),
                Ok(None) => {}
                Err(()) => failed.push(stream.id),
            }

            if let Some(root) = window.hidden.filter(|_| stream.copying.is_none()) {
                self.present_hidden(root);
            }
        }

        for id in failed {
            self.stop_stream(id, StopReason::Error);
        }
    }

    /// Track changes to named outputs and the positions of pinned regions.
    fn follow_sources(&mut self) {
        let desktop = Desktop {
            outputs: &self.outputs,
            surfaces: &self.surfaces,
        };

        let keepalive_ms = self.consent.share.settings.keepalive_ms;
        let readable = self.hdr_capture_available();

        for stream in &mut self.capture.streams {
            let resolved = stream.source.resolve(&desktop);
            let mut resized = false;

            if let Some(window) = &mut stream.window {
                let staging = match resolved {
                    Resolved::Area(area) if area != window.bounds() => {
                        let staging = window.resize(area);

                        if !stream.fit {
                            stream.resize_toplevel(area);
                            resized = true;
                        }

                        if let Some(copy) = &mut stream.copying {
                            copy.masked = true;
                        }

                        Some(staging)
                    }
                    Resolved::Gone if stream.resolved != Resolved::Gone => {
                        Some(window.take_staging())
                    }
                    _ => None,
                };

                // A worker copy can still hold a lease into the old staging.
                if let Some(staging) = staging.filter(|pixels| !pixels.is_empty()) {
                    self.capture.jobs.release(&self.sync.poll, staging);
                }
            }

            stream.update(resolved);

            let pq_offered = stream.offers_pq(readable);

            let pq_changed = pq_offered != stream.pq_offered;

            if pq_changed {
                stream.pq_offered = pq_offered;

                if let Some(copy) = &mut stream.copying
                    && stream.ring.as_ref().is_some_and(|ring| ring.fourcc == XR30)
                {
                    copy.masked = true;
                }

                stream.damage_all();
            }

            // The old pool keeps working, cropped, until the portal replaces it.
            let outgrown = stream.outgrown() && !stream.renegotiated;

            if outgrown {
                stream.renegotiated = true;
            }

            if pq_changed || outgrown || resized {
                stream.negotiate(keepalive_ms);
            }
        }
    }

    /// Send `state` where the effective state changed; the next frame shows it.
    pub(crate) fn sync_stream_states(&mut self) {
        let private = self.capture.private || self.session.lock.locked();

        for stream in &mut self.capture.streams {
            let effective = stream.effective(private);

            if effective != stream.shown {
                if let Some(copy) = &mut stream.copying {
                    copy.masked = true;
                }

                stream.shown = effective;
                stream.object.state(effective);
                stream.damage_all();
            }
        }
    }
}

/// What a window stream shows this pass; empty for other streams and once the window is gone.
#[derive(Default)]
struct WindowFrame {
    exclusion: Option<ExcludeMode>,
    /// The pointer image over the window, for streams that show it.
    pointer: Option<Placed>,
    /// Lent pixels, the byte offset of the window in them and their row pitch; only
    /// while a slot waits for them.
    pixels: Option<(PixelLease, usize, usize)>,
    /// The window's root, whose hidden surfaces the frame presents.
    hidden: Option<usize>,
}

/// Reads the window `stream` shows. `None` while its pixels are on their way back from
/// the GPU: the stream waits for a later pass.
fn window_frame(
    stream: &mut Stream,
    surfaces: &[Surface],
    exclude: &Exclusions,
    (position, cursor): ((f64, f64), &Cursor),
) -> Option<WindowFrame> {
    let armed = stream.window_armed();
    let mut frame = WindowFrame::default();
    let shown = stream.window.as_ref().map(|window| window.key());
    let Some(root) = shown.and_then(|key| window::find(surfaces, key)) else {
        return Some(frame);
    };
    let surface = &surfaces[root];

    frame.exclusion = exclude.mode(surface, surfaces);
    stream.update_window_exclusion(frame.exclusion);

    if stream.shows_window_cursor() {
        frame.pointer = cursor::window_sprite(position, surface, cursor);
    }

    let Some(window) = stream.window.as_mut().filter(|_| armed) else {
        return Some(frame);
    };
    let members = window.members(surfaces, root);

    if let Some(ring) = &mut stream.ring
        && (members.changed
            || frame.exclusion == Some(ExcludeMode::Blur) && ring.has_fresh_damage())
    {
        ring.damage_all();
    }

    let masked = frame.exclusion == Some(ExcludeMode::Mask);

    if !masked && members.readback_pending(surfaces) {
        return None;
    }

    let image = window.prepare(surfaces, &members, root, masked);
    let (pixels, offset, stride) = image.pixels(surface, window.staging());
    frame.pixels = Some((pixels.lend(), offset, stride));
    frame.hidden = (!stream.idle_traced).then_some(root);

    Some(frame)
}

/// The pointer image in slot pixels; none unless the stream shows live content with
/// the pointer over its source.
fn slot_pointer(
    shown: Shown,
    placement: Option<Placement>,
    pointer: Option<&Placed>,
    mode: Mode,
) -> Option<Placed> {
    if shown != Shown::Live {
        return None;
    }

    stream_cursor::in_slot(placement?, pointer?, mode)
}

fn stream_covered<T>(is_output: bool, covered: &[T]) -> &[T] {
    if is_output { covered } else { &[] }
}
