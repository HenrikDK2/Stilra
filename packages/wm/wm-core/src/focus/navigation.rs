//! Directional focus and swap actions.

use super::{Desktop, FocusSelection};
use crate::action::Direction;
use crate::layout::Rect;

/// A floating swap nudges by this fraction of the usable area per press.
const NUDGE_FRACTION: i32 = 20;

/// Ranking of a navigation target; the smallest candidate wins.
///
/// Field order is the comparison order of the derived `Ord`.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Candidate {
    /// Windows sharing rows (left/right) or columns (up/down) with the
    /// focused window come first.
    misaligned: bool,
    /// Edge gap to an aligned window; zero for misaligned ones.
    gap: i32,
    /// Squared distance between doubled window centers.
    distance: i128,
    index: usize,
}

impl Desktop {
    /// Moves focus, or with `swap` the focused window, toward `direction`.
    ///
    /// Fullscreen windows block navigation. Swapping a floating window
    /// nudges it instead; floating windows never swap with others.
    pub fn navigate(&mut self, direction: Direction, swap: bool) {
        let space = &mut self.spaces[self.active()];

        if space.focus_selection == FocusSelection::Unfocused {
            if !swap && let Some(id) = space.windows.get(space.index).map(|window| window.id) {
                self.focus(id);
            }

            return;
        }

        if space.windows.get(space.index).is_some_and(|w| w.fullscreen) {
            return;
        }

        let Some(focused) = space.windows.get(space.index).copied() else {
            if !swap {
                space.index = 0;
                self.cross(direction, false);
            }

            return;
        };

        if swap && focused.floating {
            let nudged = nudge(focused.rect, direction, space.area);
            self.place(focused.id, nudged);
            return;
        }

        let best = space
            .windows
            .iter()
            .enumerate()
            .filter(|&(index, _)| index != space.index)
            .filter(|(_, other)| !swap || !other.floating)
            .filter_map(|(index, other)| {
                candidate(
                    focused.rect,
                    other.rect,
                    index,
                    direction,
                    focused.floating || other.floating,
                )
            })
            .min();
        let Some(Candidate { index: target, .. }) = best else {
            // Past the last window: the neighbour output in that direction.
            self.cross(direction, swap);
            return;
        };

        // Swapped windows trade stacking positions and rectangles.
        if swap {
            let destination = space.windows[target].rect;
            let from_column = space.windows[space.index].column;
            let from_reservation = space.windows[space.index].reservation;
            space.windows[space.index].column = space.windows[target].column;
            space.windows[target].column = from_column;
            space.windows[space.index].reservation = space.windows[target].reservation;
            space.windows[target].reservation = from_reservation;
            space.windows.swap(space.index, target);
            space.windows[target].rect = destination;
            space.windows[space.index].rect = focused.rect;
        }

        let id = space.windows[target].id;

        self.focus(id)
    }

    /// Outputs are packed side by side for rendering. Navigate their configured
    /// logical rectangles with the same facing-edge preference as tiles.
    fn cross(&mut self, direction: Direction, swap: bool) {
        let origin = self.monitors[self.focused].logical;
        let best = self
            .monitors
            .iter()
            .enumerate()
            .filter(|&(index, _)| index != self.focused)
            .filter_map(|(index, monitor)| {
                candidate(origin, monitor.logical, index, direction, false)
            })
            .min();
        let Some(Candidate { index, .. }) = best else {
            return;
        };

        if swap {
            self.move_to_monitor(index);
        } else {
            self.focused = index;
        }
    }
}

/// Moves a floating window one nudge step toward `direction`.
fn nudge(rect: Rect, direction: Direction, area: Rect) -> Rect {
    let mut nudged = rect;

    match direction {
        Direction::Left => nudged.x -= area.w / NUDGE_FRACTION,
        Direction::Right => nudged.x += area.w / NUDGE_FRACTION,
        Direction::Up => nudged.y -= area.h / NUDGE_FRACTION,
        Direction::Down => nudged.y += area.h / NUDGE_FRACTION,
    }

    nudged
}

/// Tiles and outputs must lie past the origin's facing edge. When either
/// window floats, a center ahead in the requested direction is enough.
fn candidate(
    origin: Rect,
    rect: Rect,
    index: usize,
    direction: Direction,
    floating: bool,
) -> Option<Candidate> {
    let aligned_x = rect.x < origin.x + origin.w && origin.x < rect.x + rect.w;
    let aligned_y = rect.y < origin.y + origin.h && origin.y < rect.y + rect.h;

    let (gap, overlap) = match direction {
        Direction::Left => (origin.x - (rect.x + rect.w), aligned_y),
        Direction::Right => (rect.x - (origin.x + origin.w), aligned_y),
        Direction::Up => (origin.y - (rect.y + rect.h), aligned_x),
        Direction::Down => (rect.y - (origin.y + origin.h), aligned_x),
    };

    // Doubled center offsets stay integral.
    let dx = 2 * i64::from(rect.x - origin.x) + i64::from(rect.w - origin.w);
    let dy = 2 * i64::from(rect.y - origin.y) + i64::from(rect.h - origin.h);

    let ahead = match direction {
        Direction::Left => dx < 0,
        Direction::Right => dx > 0,
        Direction::Up => dy < 0,
        Direction::Down => dy > 0,
    };

    let reachable = gap >= 0 || floating && ahead;

    if !reachable {
        return None;
    }

    Some(Candidate {
        misaligned: !overlap,
        gap: if overlap { gap.max(0) } else { 0 },
        distance: i128::from(dx) * i128::from(dx) + i128::from(dy) * i128::from(dy),
        index,
    })
}
