//! Share frame delivery: fill armed ring slots from the composed frame.
//!
//! Pacing is the portal's. wm fills the oldest armed slot as soon as it has
//! damage: at once when armed with damage pending, else after the next compose
//! that damages the source. One frame per stream per loop pass, no timers, and
//! static content costs nothing beyond one check per armed stream.
//!
//! The write runs on the capture worker (`jobs.rs`); `ready` follows on
//! the main thread when it finishes. A stream has at most one write running.

#[path = "pace_copy.rs"]
mod copy;

#[cfg(feature = "unit-tests")]
#[path = "pace_tests.rs"]
mod tests;

use super::{
    StopReason,
    cursor::{self, Placed},
    hdr_stream::XR30,
    source::{Desktop, Resolved},
    stream::{MAX_STREAM_SIDE, Placement, Stream},
    stream_cursor::{self, Mode},
    window,
};

use crate::{
    handlers::share::{negotiate, protocol::wm_share_session_v1::State as Shown},
    state::State,
    trace::Event,
};

use copy::{Delivery, deliver};
pub(super) use copy::{StreamCopy, StreamWrite, finish};
use wm_core::layout::Rect;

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

    fn report_cursor(&mut self, pointer: Option<&Placed>) {
        if self.cursor.mode == Mode::Metadata {
            let pointer = slot_pointer(self.shown, self.placement, pointer, Mode::Metadata);
            let crop = self.crop();
            self.cursor.report(&self.object, pointer.as_ref(), crop);
        }
    }

    fn update_window_exclusion(&mut self, exclusion: Option<wm_core::config::ExcludeMode>) {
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
    /// Fill armed share slots. Runs from `flush_capture`, once the composed frame is complete.
    ///
    /// `pointer` is the pointer image on the output, for streams that show it.
    pub(crate) fn flush_streams(&mut self, pointer: Option<&Placed>) {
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
            let mut window_pixels = None;
            let mut frame_stride = stride;
            let mut offset = 0;
            let mut window_pointer = None;
            let mut hidden = None;

            let mut exclusion = None;
            let armed = stream.window.is_some() && stream.window_armed();

            if let Some(root) = stream
                .window
                .as_ref()
                .and_then(|window| window::find(&self.surfaces, window.key()))
            {
                let surface = &self.surfaces[root];

                exclusion = self.capture.exclude.mode(surface, &self.surfaces);
                stream.update_window_exclusion(exclusion);

                if stream.shows_window_cursor() {
                    window_pointer =
                        cursor::window_sprite(self.hover.position, surface, &self.cursor);
                }

                if armed && let Some(window) = &mut stream.window {
                    let members = window.members(&self.surfaces, root);

                    if let Some(ring) = &mut stream.ring
                        && (members.changed
                            || exclusion == Some(wm_core::config::ExcludeMode::Blur)
                                && ring.has_fresh_damage())
                    {
                        ring.damage_all();
                    }

                    if exclusion != Some(wm_core::config::ExcludeMode::Mask)
                        && members.readback_pending(&self.surfaces)
                    {
                        continue;
                    }

                    let image = window.prepare(
                        &self.surfaces,
                        &members,
                        root,
                        exclusion == Some(wm_core::config::ExcludeMode::Mask),
                    );
                    let (pixels, origin, pitch) = image.pixels(surface, window.staging());
                    window_pixels = Some(pixels.lend());
                    offset = origin;
                    frame_stride = pitch;

                    if !stream.idle_traced {
                        hidden = Some(root);
                    }
                }
            }

            let pointer = if stream.window.is_some() {
                window_pointer.as_ref()
            } else {
                pointer
            };
            stream.report_cursor(pointer);

            let covered = stream_covered(
                stream.window.is_none(),
                &self.capture.exclude.layout.covered,
            );
            let delivery = Delivery {
                frame: &self.frame,
                window_pixels,
                exclusion,
                covered,
                mask,
                offset,
                pq: pq.as_ref().filter(|_| stream.pq_offered),
                stride: frame_stride,
                pointer,
                locked: self.session_lock.locked(),
                composed_ns: stream_composed_ns(self.capture.composed_ns, stream.window.is_some()),
                jobs: &mut self.capture.jobs,
                poll: &self.dma_poll,
            };

            match deliver(stream, delivery, &mut inline_bytes, &self.trace) {
                Ok(Some(event)) => self.trace.push(Event::Capture(event)),
                Ok(None) => {}
                Err(()) => failed.push(stream.id),
            }

            if let Some(root) = hidden.filter(|_| stream.copying.is_none()) {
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

        let keepalive_ms = self.share.settings.keepalive_ms;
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
                    self.capture.jobs.release(&self.dma_poll, staging);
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
                negotiate(stream, keepalive_ms);
            }
        }
    }

    /// Send `state` where the effective state changed; the next frame shows it.
    pub(crate) fn sync_stream_states(&mut self) {
        let private = self.capture.private || self.session_lock.locked();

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

fn stream_composed_ns(composed_ns: u64, is_window: bool) -> u64 {
    if is_window || composed_ns == 0 {
        stilra_sys::time::monotonic_ns()
    } else {
        composed_ns
    }
}

fn stream_covered(is_output: bool, covered: &[wm_core::layout::Rect]) -> &[wm_core::layout::Rect] {
    if is_output { covered } else { &[] }
}
