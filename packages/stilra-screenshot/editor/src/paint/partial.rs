//! Repaints only what moved while the capture itself stands still: the overlays, and the
//! strips the edge of the selection passed over.

use std::sync::{Arc, Weak};

use stilra_ui::{Rect, Scale};
use stilra_wlclient::{SurfaceDamage, still::Still};

use super::{Model, Size, damage, extent};
use crate::raster::shaded_row;

/// A finished frame that shows the dimmed capture, a selection and the toolbar.
pub(crate) struct Shown {
    frame: Weak<Still>,
    size: Size,
    scale: Scale,
    bounds: Rect,
    /// The part shown at full brightness, in buffer pixels.
    visible: Rect,
    /// Buffer rectangles that hold every overlay.
    overlays: [Rect; 6],
}

impl Model<'_> {
    /// Describes the frame `draw` would paint, when `repaint` can reach it from the last one.
    /// Annotations, window captures, dialogs, open options and a scaled capture need `draw`.
    pub fn shown(
        &self,
        id: u32,
        name: &str,
        bounds: Rect,
        size: Size,
        scale: Scale,
    ) -> Option<Shown> {
        let frame = self.frames.get(name).filter(|frame| frame.size == size)?;
        let selection = self.selection.filter(|selection| selection.output == id);
        let plain = selection
            .is_none_or(|selection| selection.window.is_none() && selection.marks.is_empty());

        if !plain || self.context.is_some() || self.typing.is_some() || self.notice.is_some() {
            return None;
        }

        let candidate = self.candidate(id, name, bounds);
        let (toolbar, _) = self.toolbar(id, bounds);
        let mut overlays = [Rect::default(); 6];
        overlays[0] = toolbar.extent()?;

        if let Some(area) = candidate.filter(|area| !area.is_empty()) {
            let crop = self.crop_frame((name, selection), bounds, area, &toolbar);
            overlays[1..].copy_from_slice(&crop.extents());
        }

        Some(Shown {
            frame: Arc::downgrade(frame),
            size,
            scale,
            bounds,
            visible: candidate
                .unwrap_or_default()
                .scaled(scale)
                .intersection(extent(size)),
            overlays: overlays.map(|area| area.scaled(scale).intersection(extent(size))),
        })
    }
}

impl Shown {
    fn same_picture(&self, next: &Self) -> bool {
        self.frame.ptr_eq(&next.frame)
            && self.size == next.size
            && self.scale == next.scale
            && self.bounds == next.bounds
    }

    /// Where the frames can differ; `None` when a full frame is not much more work.
    fn differences(&self, next: &Self) -> Option<Vec<Rect>> {
        let mut areas = Vec::with_capacity(20);
        areas.extend(self.overlays);
        // The toolbar rarely moves.
        areas.extend(
            next.overlays
                .iter()
                .filter(|area| !self.overlays.contains(area)),
        );
        areas.extend(outside(self.visible, next.visible));
        areas.extend(outside(next.visible, self.visible));
        areas.retain(|area| !area.is_empty());
        let area = |rect: &Rect| rect.width as usize * rect.height as usize;

        (areas.iter().map(area).sum::<usize>() < self.size.area() / 2).then_some(areas)
    }
}

/// The parts of `rect` that `hole` does not cover.
fn outside(rect: Rect, hole: Rect) -> [Rect; 4] {
    let hole = rect.intersection(hole);

    if hole.is_empty() {
        return [rect, Rect::default(), Rect::default(), Rect::default()];
    }

    [
        Rect::from_edges(rect.x, rect.y, rect.right(), hole.y),
        Rect::from_edges(rect.x, hole.bottom(), rect.right(), rect.bottom()),
        Rect::from_edges(rect.x, hole.y, hole.x, hole.bottom()),
        Rect::from_edges(hole.right(), hole.y, rect.right(), hole.bottom()),
    ]
}

/// Turns `pixels` from the frame `last` into the frame `next`. Returns the damage, the same
/// a comparison of both frames finds, or `None` with `pixels` untouched.
pub(crate) fn repaint(
    (last, next): (&Shown, &Shown),
    pixels: &mut [u32],
    saved: &mut Vec<u32>,
    overlays: impl FnOnce(&mut [u32]),
) -> Option<SurfaceDamage> {
    let frame = next.frame.upgrade()?;

    if !last.same_picture(next) || pixels.len() != next.size.area() {
        return None;
    }

    let areas = last.differences(next)?;
    let stride = next.size.width as usize;
    let row = |area: &Rect, y: i32| {
        let start = y as usize * stride + area.x as usize;
        start..start + area.width as usize
    };

    // Overlapping areas are saved before any of them is restored.
    saved.clear();
    for area in &areas {
        for y in area.y..area.bottom() {
            saved.extend_from_slice(&pixels[row(area, y)]);
        }
    }
    for area in &areas {
        for y in area.y..area.bottom() {
            let row = row(area, y);
            shaded_row(
                &mut pixels[row.clone()],
                &frame.pixels[row],
                (area.x, y),
                next.visible,
            );
        }
    }
    overlays(pixels);

    let mut before = saved.as_slice();
    let mut dirty = Rect::default();
    for area in &areas {
        for y in area.y..area.bottom() {
            let (old, rest) = before.split_at(area.width as usize);
            before = rest;
            dirty = dirty.union(damage::changed(old, &pixels[row(area, y)], (area.x, y)));
        }
    }

    Some(damage::buffer(dirty))
}

#[cfg(test)]
mod tests;
