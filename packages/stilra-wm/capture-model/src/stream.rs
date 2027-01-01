//! One `wm_share_session_v1` stream: source, sizes, content state and ring.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`; protocol in
//! `handlers/share/session.rs`, frame delivery in `pace.rs`.

mod negotiate;
pub use negotiate::{LINEAR, XRGB8888};

use super::{
    pace::StreamCopy,
    ring::Ring,
    scale::Scaler,
    source::{Resolved, ShareSource},
};

use stilra_protocols::server::share::{
    wm_share_pool_v1::WmSharePoolV1,
    wm_share_session_v1::{State as Shown, WmShareSessionV1},
};

use std::{os::fd::OwnedFd, sync::Arc};
use wayland_server::backend::ClientId;
pub use wm_capture::placement::Placement;
use wm_core_api::layout::Rect;
use wm_capture::stream_cursor::Mode;
use wm_settings::config::{ExcludeMode, StreamSize};

/// `stream-size = 1080p`: streams fit inside this.
const FHD: (i32, i32) = (1920, 1080);

/// Largest stream side a portal may request; keeps every slot size within `u32`.
pub const MAX_STREAM_SIDE: u32 = 8192;

/// Sources wider than this stream at half size under `stream-size = auto`.
const AUTO_HALF_ABOVE: i32 = 3840;

/// Which consumer a stream feeds; thumbnails and stills have no trace rows or capture ring.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Stream,
    Thumbnail,
    Preview,
    Still,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent stream flags: size mode, pause, renegotiation, idle trace, protected copy"
)]
pub struct Stream {
    pub id: u32,
    pub object: WmShareSessionV1,
    pub owner: ClientId,
    pub purpose: Purpose,
    pub source: ShareSource,
    pub resolved: Resolved,
    pub window_exclusion: Option<wm_settings::config::ExcludeMode>,
    pub window: Option<Box<crate::window::Window>>,
    /// `fit`: fixed stream size, content scaled down and centered; otherwise `resize`.
    pub fit: bool,
    /// Content area size negotiated at creation; kept across retargets.
    pub size: (i32, i32),
    /// Largest content of the size mode (`constraints` max).
    pub max: (i32, i32),
    /// Resize mode keeps the creation scale: content = source * size / initial source.
    pub scale: ((i32, i32), (i32, i32)),
    pub placement: Option<Placement>,
    /// Shared with a running worker copy.
    pub scaler: Arc<Scaler>,
    pub serial: u32,
    pub paused: bool,
    /// Effective state last sent with `state`.
    pub shown: Shown,
    pub ring: Option<Ring>,
    pub pool: Option<WmSharePoolV1>,
    /// A requested pool whose ring the capture worker is still allocating.
    pub allocating: Option<WmSharePoolV1>,
    /// Renegotiation sent for the current pool after resize content outgrew it.
    pub renegotiated: bool,
    /// Frames delivered (`ready` seq).
    pub seq: u32,
    /// `capture-idle` traced for the pending capture.
    pub idle_traced: bool,
    /// The portal app's `share-dmabuf`: pools may add udmabuf dma-bufs while `/dev/udmabuf` opens.
    pub dmabuf: bool,
    /// Whether the last constraints included XRGB2101010.
    pub pq_offered: bool,
    /// Copy running on the capture worker; the next slot waits until it finishes.
    pub copying: Option<StreamCopy>,
    /// Consumers still read the oldest armed dma-buf slot; delivery waits for
    /// this sync_file, watched on the capture token.
    pub fence: Option<OwnedFd>,
    /// The last worker copy stopped early: the next runs to the end.
    pub protect: bool,
    /// Pointer mode and what the stream last showed of it.
    pub cursor: super::stream_cursor::StreamCursor,
}

/// Size a new stream requests: the portal's choice, or `setting` applied to the source.
pub fn stream_size(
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
    pub fn new(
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
                .map(|key| Box::new(crate::window::Window::new(key, area))),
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

    #[inline]
    pub fn traced(&self) -> bool {
        self.purpose == Purpose::Stream
    }

    /// Switch to another source at the kept size, in fit mode.
    pub fn retarget(&mut self, source: ShareSource, resolved: Resolved) {
        self.window = source
            .window()
            .zip(match resolved {
                Resolved::Area(area) => Some(area),
                Resolved::Gone => None,
            })
            .map(|(key, area)| Box::new(crate::window::Window::new(key, area)));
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
    pub fn update(&mut self, resolved: Resolved) {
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
    #[inline]
    pub fn outgrown(&self) -> bool {
        let (Some(placement), Some(ring)) = (self.placement, &self.ring) else {
            return false;
        };

        !self.fit && (placement.content.w > ring.width || placement.content.h > ring.height)
    }

    /// Add composed damage of `State.frame` to every slot, while live.
    #[inline]
    pub fn damage(&mut self, rect: Rect) {
        if self.shown != Shown::Live {
            return;
        }

        let projected = self.placement.and_then(|placement| placement.project(rect));

        if let (Some(projected), Some(ring)) = (projected, &mut self.ring) {
            ring.damage(projected);
        }
    }

    #[inline]
    pub fn damage_all(&mut self) {
        if let Some(ring) = &mut self.ring {
            ring.damage_all();
        }
    }

    /// Effective state: private, source gone, paused, live.
    pub fn effective(&self, private: bool) -> Shown {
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
    #[inline]
    pub fn crop(&self) -> Rect {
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
}

impl Stream {
    #[inline]
    pub fn window_armed(&self) -> bool {
        self.copying.is_none()
            && self.fence.is_none()
            && self
                .ring
                .as_ref()
                .and_then(|ring| ring.oldest_armed())
                .is_some()
            && self.shown == Shown::Live
    }

    #[inline]
    pub fn update_window_exclusion(&mut self, exclusion: Option<ExcludeMode>) {
        if exclusion != self.window_exclusion {
            self.window_exclusion = exclusion;

            if let Some(ring) = &mut self.ring {
                ring.damage_all();
            }
        }
    }

    #[inline]
    pub fn shows_window_cursor(&self) -> bool {
        self.cursor.mode != Mode::Hidden
            && self.shown == Shown::Live
            && self.window_exclusion.is_none()
    }

    /// Resize-mode window streams advertise the new buffer geometry.
    pub fn resize_toplevel(&mut self, area: Rect) {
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

impl Stream {
    #[inline]
    pub fn offers_pq(&self, readable: bool) -> bool {
        readable
            && self.cursor.mode != Mode::Embedded
            && matches!(self.source, ShareSource::Output { .. })
    }
}
