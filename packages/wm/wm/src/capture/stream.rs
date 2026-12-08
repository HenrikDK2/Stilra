//! One `wm_share_session_v1` stream: source, sizes, content state and ring.
//!
//! Behavior: `docs/behavior/behavior-capture.md` `# Screen sharing`; protocol in
//! `handlers/share/session.rs`, frame delivery in `pace.rs`.

use super::{
    pace::StreamCopy,
    ring::Ring,
    scale::Scaler,
    source::{Resolved, ShareSource},
};

use crate::handlers::share::protocol::{
    wm_share_pool_v1::WmSharePoolV1,
    wm_share_session_v1::{State as Shown, WmShareSessionV1},
};

use std::{os::fd::OwnedFd, sync::Arc};
use wayland_server::backend::ClientId;
use wm_core::{config::StreamSize, layout::Rect};

/// `stream-size = 1080p`: streams fit inside this.
const FHD: (i32, i32) = (1920, 1080);

/// Largest stream side a portal may request; keeps every slot size within `u32`.
pub(super) const MAX_STREAM_SIDE: u32 = 8192;

/// Sources wider than this stream at half size under `stream-size = auto`.
const AUTO_HALF_ABOVE: i32 = 3840;

/// Which consumer a stream feeds; thumbnails and stills have no trace rows or capture ring.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    Stream,
    Thumbnail,
    Preview,
    Still,
}

/// Placement of source pixels inside a slot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placement {
    /// Area of `State.frame` shown, buffer pixels.
    pub(crate) source: Rect,
    /// Where the (possibly scaled) content lands in the slot.
    pub(crate) content: Rect,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent stream flags: size mode, pause, renegotiation, idle trace, protected copy"
)]
pub(crate) struct Stream {
    pub(crate) id: u32,
    pub(crate) object: WmShareSessionV1,
    pub(crate) owner: ClientId,
    pub(crate) purpose: Purpose,
    pub(crate) source: ShareSource,
    pub(crate) resolved: Resolved,
    pub(super) window_exclusion: Option<wm_core::config::ExcludeMode>,
    pub(crate) window: Option<Box<super::window::Window>>,
    /// `fit`: fixed stream size, content scaled down and centered; otherwise `resize`.
    pub(crate) fit: bool,
    /// Content area size negotiated at creation; kept across retargets.
    pub(crate) size: (i32, i32),
    /// Largest content of the size mode (`constraints` max).
    pub(crate) max: (i32, i32),
    /// Resize mode keeps the creation scale: content = source * size / initial source.
    pub(super) scale: ((i32, i32), (i32, i32)),
    pub(crate) placement: Option<Placement>,
    /// Shared with a running worker copy.
    pub(crate) scaler: Arc<Scaler>,
    pub(crate) serial: u32,
    pub(crate) paused: bool,
    /// Effective state last sent with `state`.
    pub(crate) shown: Shown,
    pub(crate) ring: Option<Ring>,
    pub(crate) pool: Option<WmSharePoolV1>,
    /// A requested pool whose ring the capture worker is still allocating.
    pub(crate) allocating: Option<WmSharePoolV1>,
    /// Renegotiation sent for the current pool after resize content outgrew it.
    pub(crate) renegotiated: bool,
    /// Frames delivered (`ready` seq).
    pub(crate) seq: u32,
    /// `capture-idle` traced for the pending capture.
    pub(crate) idle_traced: bool,
    /// The portal app's `share-dmabuf`: pools may add udmabuf dma-bufs while `/dev/udmabuf` opens.
    pub(crate) dmabuf: bool,
    /// Whether the last constraints included XRGB2101010.
    pub(crate) pq_offered: bool,
    /// Copy running on the capture worker; the next slot waits until it finishes.
    pub(crate) copying: Option<StreamCopy>,
    /// Consumers still read the oldest armed dma-buf slot; delivery waits for
    /// this sync_file, watched on the capture token.
    pub(crate) fence: Option<OwnedFd>,
    /// The last worker copy stopped early: the next runs to the end.
    pub(crate) protect: bool,
    /// Pointer mode and what the stream last showed of it.
    pub(crate) cursor: super::stream_cursor::StreamCursor,
}

/// Size a new stream requests: the portal's choice, or `setting` applied to the source.
pub(crate) fn stream_size(
    source: &ShareSource,
    area: Rect,
    requested: (u32, u32),
    setting: StreamSize,
) -> (i32, i32) {
    match source {
        ShareSource::Thumbnail {
            max_width,
            max_height,
            ..
        } => {
            let fitted = fit((area.w, area.h), (*max_width as i32, *max_height as i32));
            (fitted.0.max(1), fitted.1.max(1))
        }
        ShareSource::Still(_) => (area.w, area.h),
        _ if source.window().is_some() && requested == (0, 0) => (area.w, area.h),
        _ if requested.0 > 0 && requested.1 > 0 => (
            requested.0.min(MAX_STREAM_SIDE) as i32,
            requested.1.min(MAX_STREAM_SIDE) as i32,
        ),
        _ => match setting {
            StreamSize::Native => (area.w, area.h),
            StreamSize::Half => halved(area),
            StreamSize::Fhd => fit((area.w, area.h), FHD),
            StreamSize::Auto if area.w > AUTO_HALF_ABOVE => halved(area),
            StreamSize::Auto => (area.w, area.h),
        },
    }
}

fn halved(area: Rect) -> (i32, i32) {
    ((area.w / 2).max(1), (area.h / 2).max(1))
}

/// Largest size of `content` inside `bounds` keeping its aspect, never upscaled.
fn fit(content: (i32, i32), bounds: (i32, i32)) -> (i32, i32) {
    let (width, height) = (i64::from(content.0), i64::from(content.1));
    let (max_width, max_height) = (i64::from(bounds.0), i64::from(bounds.1));

    if width <= max_width && height <= max_height {
        return content;
    }

    // Prefer filling the height; fall back to filling the width. Rounding to the
    // nearest pixel keeps a fitted size stable when fitted again into itself.
    let height_bound = (width * max_height + height / 2) / height;

    if height_bound <= max_width {
        return (height_bound.max(1) as i32, max_height as i32);
    }

    let width_bound = ((height * max_width + width / 2) / width).min(max_height);

    (max_width as i32, width_bound.max(1) as i32)
}

impl Stream {
    #[expect(
        clippy::too_many_arguments,
        reason = "one constructor for the create_session arguments"
    )]
    pub(crate) fn new(
        id: u32,
        object: WmShareSessionV1,
        owner: ClientId,
        source: ShareSource,
        area: Rect,
        fit: bool,
        size: (i32, i32),
        max: (i32, i32),
    ) -> Self {
        let purpose = match source {
            ShareSource::Thumbnail { .. } => Purpose::Thumbnail,
            ShareSource::Still(_) => Purpose::Still,
            _ => Purpose::Stream,
        };

        let mut stream = Self {
            id,
            object,
            owner,
            purpose,
            window_exclusion: None,
            window: source
                .window()
                .map(|key| Box::new(super::window::Window::new(key, area))),
            source,
            resolved: Resolved::Area(area),
            fit,
            size,
            max,
            scale: (size, (area.w, area.h)),
            placement: None,
            scaler: Arc::default(),
            serial: 0,
            paused: false,
            shown: Shown::Live,
            ring: None,
            pool: None,
            allocating: None,
            renegotiated: false,
            seq: 0,
            idle_traced: false,
            copying: None,
            fence: None,
            protect: false,
            cursor: super::stream_cursor::StreamCursor::default(),
            dmabuf: false,
            pq_offered: false,
        };

        stream.place();
        stream
    }

    pub(crate) fn traced(&self) -> bool {
        self.purpose == Purpose::Stream
    }

    /// Switch to another source at the kept size, in fit mode.
    pub(crate) fn retarget(&mut self, source: ShareSource, resolved: Resolved) {
        self.window = source
            .window()
            .zip(match resolved {
                Resolved::Area(area) => Some(area),
                Resolved::Gone => None,
            })
            .map(|(key, area)| Box::new(super::window::Window::new(key, area)));
        self.window_exclusion = None;
        self.source = source;

        if let Some(copy) = &mut self.copying {
            copy.masked = true;
        }

        self.fit = true;
        self.resolved = resolved;
        self.place();
        self.damage_all();
    }

    /// Apply a new resolution of the same source (pinned region moved, output back).
    pub(crate) fn update(&mut self, resolved: Resolved) {
        if resolved == self.resolved {
            return;
        }

        self.resolved = resolved;
        self.place();

        // Paused, private and closed streams already showed their one card frame.
        if self.shown == Shown::Live {
            self.damage_all();
        }
    }

    /// Resize-mode content no longer fits the pool, so the portal needs a bigger one.
    pub(crate) fn outgrown(&self) -> bool {
        let (Some(placement), Some(ring)) = (self.placement, &self.ring) else {
            return false;
        };

        !self.fit && (placement.content.w > ring.width || placement.content.h > ring.height)
    }

    /// Add composed damage of `State.frame` to every slot, while live.
    pub(crate) fn damage(&mut self, rect: Rect) {
        if self.shown != Shown::Live {
            return;
        }

        if let (Some(projected), Some(ring)) = (self.project(rect), &mut self.ring) {
            ring.damage(projected);
        }
    }

    pub(crate) fn damage_all(&mut self) {
        if let Some(ring) = &mut self.ring {
            ring.damage_all();
        }
    }

    /// Effective state: private, source gone, paused, live.
    pub(crate) fn effective(&self, private: bool) -> Shown {
        if private {
            Shown::Private
        } else if !matches!(self.resolved, Resolved::Area(_)) {
            Shown::SourceGone
        } else if self.paused {
            Shown::Paused
        } else {
            Shown::Live
        }
    }

    /// Content rectangle reported as crop (VideoCrop).
    ///
    /// Never larger than the pool: a smaller pool than the stream size, or resize
    /// content that outgrew the pool until the portal replaces it, stays cropped.
    pub(crate) fn crop(&self) -> Rect {
        let crop = match self.placement {
            Some(placement) if !self.fit || self.purpose == Purpose::Preview => placement.content,
            _ => Rect::new(0, 0, self.size.0, self.size.1),
        };

        match &self.ring {
            Some(ring) => crop.clip(ring.bounds()),
            None => crop,
        }
    }

    /// Recompute where the source lands in the slot.
    fn place(&mut self) {
        let Resolved::Area(source) = self.resolved else {
            self.placement = None;
            return;
        };

        let content = if self.fit {
            let (width, height) = fit((source.w, source.h), self.size);
            Rect::new(
                (self.size.0 - width) / 2,
                (self.size.1 - height) / 2,
                width,
                height,
            )
        } else {
            let ((num_w, num_h), (den_w, den_h)) = self.scale;
            let width = i64::from(source.w) * i64::from(num_w) / i64::from(den_w.max(1));
            let height = i64::from(source.h) * i64::from(num_h) / i64::from(den_h.max(1));

            Rect::new(
                0,
                0,
                (width as i32).clamp(1, self.max.0),
                (height as i32).clamp(1, self.max.1),
            )
        };

        // A worker copy may still hold the old tables; it keeps them.
        Arc::make_mut(&mut self.scaler).prepare((source.w, source.h), (content.w, content.h));
        self.placement = Some(Placement { source, content });
    }

    /// Map `rect` of `State.frame` to the slot pixels it changes.
    pub(crate) fn project(&self, rect: Rect) -> Option<Rect> {
        let placement = self.placement?;
        let visible = rect.clip(placement.source);

        if visible.w <= 0 || visible.h <= 0 {
            return None;
        }

        let (source, content) = (placement.source, placement.content);
        // Scale an offset from source to content pixels; edges round outward.
        let scale = |offset: i32, origin: i32, from: i32, to: i32, round_up: bool| {
            let value = i64::from(offset) * i64::from(to);
            let divisor = i64::from(from.max(1));

            let scaled = if round_up {
                (value + divisor - 1) / divisor
            } else {
                value / divisor
            };

            scaled as i32 + origin
        };

        let left = scale(visible.x - source.x, content.x, source.w, content.w, false);
        let top = scale(visible.y - source.y, content.y, source.h, content.h, false);
        let right = scale(
            visible.x + visible.w - source.x,
            content.x,
            source.w,
            content.w,
            true,
        );
        let bottom = scale(
            visible.y + visible.h - source.y,
            content.y,
            source.h,
            content.h,
            true,
        );

        Some(Rect::new(left, top, right - left, bottom - top))
    }
}
