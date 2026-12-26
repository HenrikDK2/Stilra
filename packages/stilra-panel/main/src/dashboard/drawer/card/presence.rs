//! Arrival and departure of notification entry cards in the open history. An arriving card
//! slides in from the right edge, a dismissed one slides out; the list glides over the gap
//! with the shared row slide. Idle history holds no state and asks for no frames.

use crate::dashboard::details::{Action, Kind, Row};
use stilra_app::motion::Transition;

const ENTER_MS: u64 = 240;
/// The cards below make room first, so the new card does not cross them.
const ENTER_DELAY_MS: u64 = 60;
const EXIT_MS: u64 = 160;
/// Each further card of a Clear all leaves this much later, up to `STAGGER_CAP` cards.
const STAGGER_MS: u64 = 35;
const STAGGER_CAP: u64 = 8;

fn nanos(millis: u64) -> u64 {
    crate::dashboard::drawer::motion_time(millis).as_nanos() as u64
}

struct Span {
    id: u32,
    curve: Transition,
    end: u64,
}

impl Span {
    fn new(id: u32, start: u64, millis: u64) -> Self {
        let length = nanos(millis);
        Self {
            id,
            curve: Transition::new(start, length),
            end: start + length,
        }
    }
}

#[derive(Default)]
pub struct Presence {
    /// Notification id of every row, 0 for rows that belong to none.
    owner: Vec<u32>,
    entering: Vec<Span>,
    leaving: Vec<Span>,
    /// Horizontal offset of each moving card, refreshed by `step`.
    shifts: Vec<(u32, i32)>,
    /// A Clear all row kept below the leaving cards until they are gone.
    footer: bool,
}

impl Presence {
    /// Rebuilds the row owners after the rows changed.
    pub fn index(&mut self, rows: &[Row]) {
        let mut id = 0;
        self.owner.clear();
        self.owner.extend(rows.iter().map(|row| {
            match row.kind {
                Kind::Notice { id: next, .. } => id = next,
                _ if row.action == Some(Action::ClearAll) => id = 0,
                _ => {}
            }
            id
        }));
    }

    pub fn owner(&self, index: usize) -> u32 {
        self.owner.get(index).copied().unwrap_or_default()
    }

    pub fn is_leaving(&self, id: u32) -> bool {
        self.leaving.iter().any(|span| span.id == id)
    }

    /// Card `id` slides in.
    pub fn enter(&mut self, id: u32, now: u64) {
        let start = now + nanos(ENTER_DELAY_MS);
        self.entering.push(Span::new(id, start, ENTER_MS));
    }

    /// Card `id` slides out as the `order`-th of its batch.
    pub fn leave(&mut self, id: u32, now: u64, order: u64) {
        let start = now + nanos(order.min(STAGGER_CAP) * STAGGER_MS);
        self.leaving.push(Span::new(id, start, EXIT_MS));
        self.entering.retain(|span| span.id != id);
    }

    pub fn cancel_exits(&mut self, live: &std::collections::HashSet<u32>) {
        self.leaving.retain(|span| !live.contains(&span.id));
    }

    pub fn keep_footer(&mut self) {
        self.footer = true;
    }

    /// Horizontal offset of row `index` in pixels, 0 when settled.
    pub fn shift(&self, index: usize) -> i32 {
        let id = self.owner(index);

        if id == 0 || self.shifts.is_empty() {
            return 0;
        }

        self.shifts
            .iter()
            .find(|(owner, _)| *owner == id)
            .map_or(0, |(_, shift)| *shift)
    }

    /// Advances to `now`; true while a card moved or still waits to. Without `animate`
    /// arrivals appear and departures end at once.
    pub fn step(&mut self, now: u64, animate: bool, width: i32) -> bool {
        let moving = !self.entering.is_empty() || !self.leaving.is_empty();
        self.shifts.clear();

        if !animate {
            self.entering.clear();
            return moving;
        }

        let travel = width as f32;

        for span in &self.entering {
            let left = 1. - span.curve.ease_out_cubic(now);
            self.shifts.push((span.id, (travel * left).round() as i32));
        }

        for span in &self.leaving {
            let gone = span.curve.ease_in_cubic(now);
            self.shifts.push((span.id, (travel * gone).round() as i32));
        }

        self.entering.retain(|span| span.end > now);
        moving
    }

    /// Once every departing card is out: their ids, to drop from the list.
    pub fn finished(&mut self, now: u64, animate: bool) -> Option<Vec<u32>> {
        let done = !self.leaving.is_empty()
            && (!animate || self.leaving.iter().all(|span| span.end <= now));

        done.then(|| self.leaving.drain(..).map(|span| span.id).collect())
    }

    /// Takes the stale Clear all flag, set while departing cards keep the footer.
    pub fn take_footer(&mut self) -> bool {
        std::mem::take(&mut self.footer)
    }
}
