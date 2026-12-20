//! Reuse partition buffers on the renderer thread, like the scene scratch.
use super::{Rect, visible};
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Scratch {
    pub(super) pieces: Vec<Rect>,
    parts: Vec<Rect>,
    next: Vec<Rect>,
}

pub(super) fn with_scratch<T>(draw: impl FnOnce(&mut Scratch) -> T) -> T {
    thread_local! {
        static SCRATCH: RefCell<Scratch> = RefCell::default();
    }
    SCRATCH.with_borrow_mut(|scratch| {
        let result = draw(scratch);
        for buffer in [&mut scratch.pieces, &mut scratch.parts, &mut scratch.next] {
            // Keep at most 4 KiB per list between draws, irrespective of client input.
            if buffer.capacity() > 256 {
                drop(std::mem::take(buffer));
            } else {
                buffer.clear();
            }
        }
        result
    })
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn repeated_partitions_reuse_their_buffers_and_release_large_peaks() {
    let run = || {
        with_scratch(|scratch| {
            assert!(scratch.pieces.is_empty());
            scratch
                .pieces
                .extend([Rect::new(1, 1, 2, 2), Rect::new(2, 2, 2, 2)]);
            assert!(!scratch.partition(Rect::new(0, 0, 10, 10)).is_empty());
            [
                scratch.pieces.as_ptr(),
                scratch.parts.as_ptr(),
                scratch.next.as_ptr(),
            ]
        })
    };
    let buffers = run();
    for _ in 0..100 {
        assert_eq!(run(), buffers);
    }
    with_scratch(|s| {
        for list in [&mut s.pieces, &mut s.parts, &mut s.next] {
            list.reserve(1024);
        }
    });
    with_scratch(|s| {
        for list in [&s.pieces, &s.parts, &s.next] {
            assert_eq!(list.capacity(), 0);
        }
    });
}

impl Scratch {
    /// Pieces of `base` not covered by any rectangle in `cutouts`.
    pub(super) fn partition(&mut self, base: Rect) -> &[Rect] {
        let Self {
            pieces,
            parts,
            next,
        } = self;
        parts.clear();
        parts.push(base);
        for &cut in pieces.iter() {
            next.clear();
            for rect in parts.drain(..) {
                let overlap = rect.clip(cut);
                if !visible(overlap) {
                    next.push(rect);
                    continue;
                }
                if overlap.y > rect.y {
                    next.push(Rect::new(rect.x, rect.y, rect.w, overlap.y - rect.y));
                }
                let overlap_bottom = overlap.y + overlap.h;
                let rect_bottom = rect.y + rect.h;
                if overlap_bottom < rect_bottom {
                    next.push(Rect::new(
                        rect.x,
                        overlap_bottom,
                        rect.w,
                        rect_bottom - overlap_bottom,
                    ));
                }
                if overlap.x > rect.x {
                    next.push(Rect::new(rect.x, overlap.y, overlap.x - rect.x, overlap.h));
                }
                let overlap_right = overlap.x + overlap.w;
                let rect_right = rect.x + rect.w;
                if overlap_right < rect_right {
                    next.push(Rect::new(
                        overlap_right,
                        overlap.y,
                        rect_right - overlap_right,
                        overlap.h,
                    ));
                }
            }
            std::mem::swap(parts, next);
            if parts.is_empty() {
                break;
            }
        }
        parts
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn subtract_rects_partitions_unfiltered_panel_edges_without_overlap() {
    let panel = Rect::new(0, 0, 72, 200);
    let pills = [Rect::new(8, 12, 56, 60), Rect::new(8, 100, 56, 80)];
    let mut scratch = Scratch::default();
    scratch.pieces.extend(pills);
    let strips = scratch.partition(panel);
    let area = |r: Rect| i64::from(r.w) * i64::from(r.h);
    let remaining: i64 = strips.iter().copied().map(area).sum();
    let covered: i64 = pills.iter().copied().map(area).sum();
    assert_eq!(remaining + covered, area(panel));
    for strip in strips {
        for pill in &pills {
            assert!(!visible(strip.clip(*pill)));
        }
    }
    scratch.pieces.clear();
    scratch.pieces.push(panel);
    assert!(scratch.partition(panel).is_empty());
}
