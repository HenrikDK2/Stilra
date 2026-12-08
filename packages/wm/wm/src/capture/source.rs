//! Portal capture sources (`wm_share_source_v1`): what a stream shows and where it lands.
//!
//! Behavior: `docs/behavior/behavior-capture.md` `# Screen sharing`.
//! Coordinates from the portal are
//! logical pixels local to the named output. Resolved areas use canvas pixels.

use crate::state::Output;
use std::fmt;
use stilra_scale::Scale;
use wm_core::layout::Rect;

/// Part of a wide output an ultrawide source shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Center,
    Left,
    Right,
}

/// A region kept at a fixed offset from a toplevel's top-left corner.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pin {
    pub(crate) handle: u32,
    pub(crate) dx: i32,
    pub(crate) dy: i32,
}

/// One `wm_share_source_v1` descriptor. Immutable once created.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum ShareSource {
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
pub(crate) enum Resolved {
    /// Rectangle of `State.frame` in buffer pixels, never empty.
    Area(Rect),
    /// Output removed or toplevel gone: the closed card.
    Gone,
}

/// Facts about the desktop a source resolves against.
pub(crate) struct Desktop<'a> {
    pub(crate) outputs: &'a [Output],
    pub(crate) surfaces: &'a [crate::state::Surface],
}

impl Desktop<'_> {
    pub(crate) fn output(&self, name: &str) -> Option<&Output> {
        self.outputs.iter().find(|output| output.name == name)
    }

    /// Rectangle of a mapped toplevel by picker handle (wm window id).
    pub(crate) fn toplevel(&self, handle: u32) -> Option<Rect> {
        self.surfaces
            .iter()
            .find(|surface| surface.id == handle && surface.mapped)
            .and_then(|surface| surface.rect)
    }
}

impl ShareSource {
    /// Wrappers (switchable, thumbnail, still) cannot wrap one another.
    pub(crate) fn is_wrapper(&self) -> bool {
        matches!(
            self,
            Self::Switchable(_) | Self::Thumbnail { .. } | Self::Still(_)
        )
    }

    /// A region that follows a toplevel, so it must be re-resolved every frame.
    pub(crate) fn pinned(&self) -> bool {
        matches!(self, Self::Region { pin: Some(_), .. })
    }

    /// The source a wrapper shows; plain sources are their own content.
    pub(crate) fn content(&self) -> &Self {
        match self {
            Self::Switchable(inner) | Self::Still(inner) => inner,
            Self::Thumbnail { inner, .. } => inner,
            plain => plain,
        }
    }

    pub(crate) fn window(&self) -> Option<(u32, u64)> {
        match self.content() {
            Self::Toplevel {
                handle,
                generation: Some(generation),
            } => Some((*handle, *generation)),
            _ => None,
        }
    }

    pub(crate) fn resolve(&self, desktop: &Desktop<'_>) -> Resolved {
        let area = match self.content() {
            Self::Output { output: name } => desktop.output(name).map(|output| output.canvas),
            Self::Region {
                output: name,
                rect,
                pin,
            } => {
                let Some(output) = desktop.output(name) else {
                    return Resolved::Gone;
                };

                let area = match pin {
                    None => output_crop(output, *rect),
                    Some(pin) => match desktop.toplevel(pin.handle) {
                        Some(top) => Rect::new(
                            top.x.saturating_add(pin.dx),
                            top.y.saturating_add(pin.dy),
                            output.scale.to_physical(rect.w),
                            output.scale.to_physical(rect.h),
                        ),
                        None => return Resolved::Gone,
                    },
                };

                Some(area.clip(output.canvas))
            }
            Self::Ultrawide { output: name, part } => desktop
                .output(name)
                .map(|output| ultrawide(output.canvas, *part)),
            Self::Toplevel { .. } => self.window().and_then(|key| {
                super::window::find(desktop.surfaces, key)
                    .map(|index| super::window::buffer_bounds(&desktop.surfaces[index]))
            }),
            Self::Switchable(_) | Self::Thumbnail { .. } | Self::Still(_) => None,
        };

        match area {
            Some(area) if area.w > 0 && area.h > 0 => Resolved::Area(area),
            _ => Resolved::Gone,
        }
    }

    /// The `src=` value of the `capture-session` trace row.
    pub(crate) fn label(&self, desktop: &Desktop<'_>) -> Label {
        match (self.content(), self.resolve(desktop)) {
            (Self::Output { output }, _) => Label::Output(output.clone()),
            (Self::Toplevel { handle, .. }, _) => Label::Toplevel(*handle),
            (_, Resolved::Area(area)) => Label::Region(area),
            (Self::Region { rect, .. }, _) => Label::Region(*rect),
            _ => Label::Region(Rect::default()),
        }
    }
}

/// Clip an output-local logical region and convert its edges to canvas pixels.
pub(crate) fn output_crop(output: &Output, rect: Rect) -> Rect {
    let (width, height) = output.logical_size();
    let scale = Scale::from_units(output.scale.units_120());
    let horizontal = scale.crop_span(rect.x, rect.w, (width, output.canvas.w));
    let vertical = scale.crop_span(rect.y, rect.h, (height, output.canvas.h));

    let (Some((x, w)), Some((y, h))) = (horizontal, vertical) else {
        return Rect::default();
    };

    Rect::new(output.canvas.x + x, output.canvas.y + y, w, h)
}

/// The 16:9 middle at full height, or one half, of `output`.
fn ultrawide(output: Rect, part: Part) -> Rect {
    let half = output.w / 2;

    match part {
        Part::Center => {
            let width = (output.h * 16 / 9).min(output.w);
            Rect::new(output.x + (output.w - width) / 2, output.y, width, output.h)
        }
        Part::Left => Rect::new(output.x, output.y, half, output.h),
        Part::Right => Rect::new(output.x + half, output.y, output.w - half, output.h),
    }
}

/// Source of a `capture-session` trace row.
pub(crate) enum Label {
    Output(String),
    Toplevel(u32),
    Region(Rect),
}

impl fmt::Display for Label {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Output(name) => write!(out, "output:{name}"),
            Self::Toplevel(handle) => write!(out, "toplevel:{handle}"),
            Self::Region(r) => write!(out, "region:{},{},{},{}", r.x, r.y, r.w, r.h),
        }
    }
}
