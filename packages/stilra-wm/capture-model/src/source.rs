//! Portal capture sources (`wm_share_source_v1`). Resolving one against the desktop is
//! `stilra-wm`'s `capture/source.rs`.

use wm_core_api::layout::Rect;

/// Part of a wide output an ultrawide source shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Center,
    Left,
    Right,
}

/// A region kept at a fixed offset from a toplevel's top-left corner.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pin {
    pub handle: u32,
    pub dx: i32,
    pub dy: i32,
}

/// One `wm_share_source_v1` descriptor. Immutable once created.
#[derive(Clone, PartialEq, Eq)]
pub enum ShareSource {
    Output {
        output: String,
    },
    Region {
        output: String,
        rect: Rect,
        pin: Option<Pin>,
    },
    Ultrawide {
        output: String,
        part: Part,
    },
    Toplevel {
        handle: u32,
        generation: Option<u64>,
    },
    Switchable(Box<ShareSource>),
    Thumbnail {
        inner: Box<ShareSource>,
        max_width: u32,
        max_height: u32,
    },
    Still(Box<ShareSource>),
}

/// Where a source's pixels are, resolved against the current desktop.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Resolved {
    /// Rectangle of `State.frame` in buffer pixels, never empty.
    Area(Rect),
    /// Output removed or toplevel gone: the closed card.
    Gone,
}

impl ShareSource {
    /// Wrappers (switchable, thumbnail, still) cannot wrap one another.
    pub fn is_wrapper(&self) -> bool {
        matches!(
            self,
            Self::Switchable(_) | Self::Thumbnail { .. } | Self::Still(_)
        )
    }

    /// A region that follows a toplevel, so it must be re-resolved every frame.
    #[inline]
    pub fn pinned(&self) -> bool {
        matches!(self, Self::Region { pin: Some(_), .. })
    }

    /// The source a wrapper shows; plain sources are their own content.
    #[inline]
    pub fn content(&self) -> &Self {
        match self {
            Self::Switchable(inner) | Self::Still(inner) => inner,
            Self::Thumbnail { inner, .. } => inner,
            plain => plain,
        }
    }

    #[inline]
    pub fn window(&self) -> Option<(u32, u64)> {
        match self.content() {
            Self::Toplevel {
                handle,
                generation: Some(generation),
            } => Some((*handle, *generation)),
            _ => None,
        }
    }
}
