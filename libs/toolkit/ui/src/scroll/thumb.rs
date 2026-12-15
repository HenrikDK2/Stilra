//! Geometry and pointer mapping for a vertical scrollbar.
use crate::Rect;

/// The painted thumb, with a minimum height of sixteen pixels where space permits.
pub fn bounds(track: Rect, scroll: i32, max_scroll: i32) -> Option<Rect> {
    if max_scroll <= 0 || track.is_empty() {
        return None;
    }

    let length = i64::from(track.height);
    let max = i64::from(max_scroll);
    let height = (length * length / (length + max)).clamp(length.min(16), length);
    let position = (length - height) * i64::from(scroll.clamp(0, max_scroll)) / max;
    Some(Rect::new(
        track.x,
        track.y + position as i32,
        track.width,
        height as i32,
    ))
}

/// A press on the track seeks directly. A thumb grab keeps the original pixel offset.
#[derive(Clone, Copy)]
pub enum Drag {
    Track,
    Thumb { y: i32, scroll: i32 },
}

impl Drag {
    pub fn begin(track: Rect, scroll: i32, max_scroll: i32, y: i32) -> Option<Self> {
        let thumb = bounds(track, scroll, max_scroll)?;
        Some(if (thumb.y..thumb.bottom()).contains(&y) {
            Self::Thumb { y, scroll }
        } else {
            Self::Track
        })
    }

    /// Resolve motion against the current range, including changes while held.
    pub fn offset(self, track: Rect, max_scroll: i32, y: i32) -> i32 {
        if max_scroll <= 0 || track.is_empty() {
            return 0;
        }
        let max = i64::from(max_scroll);
        let Self::Thumb { y: start, scroll } = self else {
            let position = i64::from(y.clamp(track.y, track.bottom()) - track.y);
            let length = i64::from(track.height);
            return ((position * max + length / 2) / length) as i32;
        };

        let scroll = scroll.clamp(0, max_scroll);
        let thumb = bounds(track, scroll, max_scroll).expect("scrollable track");
        let travel = i64::from(track.height - thumb.height);
        let delta = i64::from(y) - i64::from(start);
        if delta == 0 || travel == 0 {
            return scroll;
        }
        let position = i64::from(thumb.y - track.y) + delta;
        if position <= 0 {
            return 0;
        }
        if position >= travel {
            return max_scroll;
        }
        // Painting rounds down. Constrain the rounded change to the offsets
        // that paint this exact track pixel, even for short scroll ranges.
        let first = (position * max + travel - 1) / travel;
        let last = ((position + 1) * max - 1) / travel;
        let change = (delta * max + travel / 2).div_euclid(travel);
        (i64::from(scroll) + change).clamp(first, last) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_follows_each_track_pixel_from_either_edge_of_the_thumb() {
        let track = Rect::new(0, 40, 6, 300);
        for max in [1, 120, 790, i32::MAX] {
            let scroll = max / 3;
            let thumb = bounds(track, scroll, max).unwrap();
            for y in [thumb.y, thumb.bottom() - 1] {
                let drag = Drag::begin(track, scroll, max, y).unwrap();
                assert_eq!(drag.offset(track, max, y), scroll);
                for top in track.y..=track.bottom() - thumb.height {
                    let offset = drag.offset(track, max, y + top - thumb.y);
                    assert_eq!(bounds(track, offset, max).unwrap().y, top);
                }
                assert_eq!(drag.offset(track, max, i32::MIN), 0);
                assert_eq!(drag.offset(track, max, i32::MAX), max);
            }
        }
    }

    #[test]
    fn collapsed_ranges_and_short_tracks_have_no_thumb_travel() {
        let track = Rect::new(0, 0, 6, 12);
        assert!(Drag::begin(track, 0, 0, 0).is_none());
        let drag = Drag::begin(track, 32, 90, 6).unwrap();
        assert_eq!(drag.offset(track, 90, 50), 32);
        assert_eq!(drag.offset(track, 0, 50), 0);
    }
}
