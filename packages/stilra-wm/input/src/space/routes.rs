//! Only diagonally isolated outputs need a jump without a facing edge.
use super::{Output, Rect};
use std::cell::RefCell;

fn face(first: Rect, second: Rect) -> bool {
    let overlap = |x: i32, w: i32, y: i32, h: i32| {
        w > 0
            && h > 0
            && i64::from(x) < i64::from(y) + i64::from(h)
            && i64::from(y) < i64::from(x) + i64::from(w)
    };
    overlap(first.x, first.w, second.x, second.w) || overlap(first.y, first.h, second.y, second.h)
}

#[derive(Default)]
struct Routes {
    layout: Vec<Rect>,
    groups: Vec<usize>,
}

impl Routes {
    fn refresh(&mut self, outputs: &[Output]) {
        if self
            .layout
            .iter()
            .copied()
            .eq(outputs.iter().map(Output::logical_rect))
        {
            return;
        }

        self.layout.clear();
        self.layout.extend(outputs.iter().map(Output::logical_rect));
        self.groups.clear();
        self.groups.extend(0..outputs.len());

        for (index, rect) in self.layout.iter().enumerate() {
            if rect.w <= 0 || rect.h <= 0 {
                continue;
            }

            for (other, prev) in self.layout[..index].iter().enumerate() {
                if prev.w <= 0 || prev.h <= 0 || !face(*rect, *prev) {
                    continue;
                }

                let old = self.groups[other];
                let new = self.groups[index];
                for entry in &mut self.groups {
                    if *entry == old {
                        *entry = new;
                    }
                }
            }
        }
    }
}

pub(super) fn connected(outputs: &[Output], origin: usize, other: usize) -> bool {
    if face(
        outputs[origin].logical_rect(),
        outputs[other].logical_rect(),
    ) {
        return true;
    }

    // Revalidate the ordered rectangles before each use, including after
    // hotplug, rescale or rearrangement on the same event-loop thread.
    thread_local! {
        static CACHE: RefCell<Routes> = RefCell::new(Routes::default());
    }

    CACHE.with_borrow_mut(|routes| {
        routes.refresh(outputs);
        routes.groups[origin] == routes.groups[other]
    })
}
