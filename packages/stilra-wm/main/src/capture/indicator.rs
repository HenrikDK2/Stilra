//! Display-only screen-share decoration. Capture sources always read the clean scene.

use super::Capture;
use super::source::Desktop;
use super::source::ResolveSource;
use super::source::Resolved;
use super::stream::Purpose;
use super::window;
use crate::capture::ApplyExclusions as _;
use crate::state::access::AccessState as _;

use crate::state::State;
use crate::state::Surface;

use wm_capture_model::indicator::Pixels;
pub(crate) use wm_capture_model::indicator::Strip;
use wm_capture_model::indicator::append;
use wm_core::layout::Rect;

impl State {
    pub(crate) fn prepare_share_indicator(&mut self) {
        let idle = self.capture.streams.is_empty() && self.capture.sessions.is_empty();

        if idle && self.capture.indicator.strips.is_empty() {
            if self.capture.indicator.next.capacity() != 0 {
                self.capture.indicator.next = Vec::new();
            }

            return;
        }

        let desktop = Desktop {
            outputs: &self.outputs,
            surfaces: &self.surfaces,
        };

        let bounds = self.bounds();
        let shown = self.consent.share.settings.border
            && !self.capture.private
            && !self.session.lock.locked();

        if shown {
            mark_shared(&mut self.capture, &desktop, bounds);
        }

        self.capture.indicator.show_next(&mut self.dirty);

        if idle {
            self.capture.indicator.strips = Vec::new();
            self.capture.indicator.next = Vec::new();
        }
    }
}

pub(crate) trait ShareIndicator {
    /// Re-packs the indicator colors through the current output transform.
    fn refresh_indicator_colors(&mut self);
}

impl ShareIndicator for State {
    fn refresh_indicator_colors(&mut self) {
        let transform = self
            .render
            .output_color
            .as_ref()
            .map(|color| color.frame_transform());

        self.capture
            .indicator
            .configure(&self.style.theme, transform);
    }
}

/// Collects the strips around everything streams and sharing sessions show.
fn mark_shared(capture: &mut Capture, desktop: &Desktop<'_>, bounds: Rect) {
    let indicator = &mut capture.indicator;
    // perf-ok: one lookup per window stream or session (a few), only while sharing.
    let find = |key| window::find(desktop.surfaces, key).map(|index| &desktop.surfaces[index]);

    for stream in &capture.streams {
        if stream.purpose != Purpose::Stream || stream.paused {
            continue;
        }

        if let Some(key) = stream.source.window() {
            if let Some(surface) = find(key)
                && capture.exclude.mode(surface, desktop.surfaces).is_none()
            {
                append_window(&mut indicator.next, surface, bounds, indicator.colors);
            }
        } else if let Resolved::Area(area) = stream.source.resolve(desktop) {
            append(&mut indicator.next, area, bounds, indicator.colors);
        }
    }

    for session in &capture.sessions {
        if session.is_sharing()
            && !session.held
            && !session.detached
            && let Some(window) = &session.window
            && let Some(surface) = find(window.key())
        {
            append_window(&mut indicator.next, surface, bounds, indicator.colors);
        }
    }
}

fn append_window(ring: &mut Vec<Strip>, surface: &Surface, bounds: Rect, colors: [Pixels; 2]) {
    if let Some(visual) = surface.visual {
        let clip = visual.clip.map_or(bounds, |clip| bounds.clip(clip));

        append(ring, surface.content_in(visual.tile), clip, colors);
    } else if let Some(tile) = surface.rect {
        append(ring, surface.content_in(tile), bounds, colors);
    }
}
