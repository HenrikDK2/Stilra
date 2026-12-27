//! Keeps dismissed notification entries in the list while they slide out, then lets the
//! rows below glide over the gap. A departing entry stays in `Options::rows` without its
//! actions, so geometry and scrolling stay stable and no click or key reaches it.

use super::{Action, Kind, Options, Row, slide};
use crate::dashboard::drawer::Presence;
use std::ops::Range;
use std::time::Instant;

/// Rows of each entry (head through gap) and whether Clear all ends the list.
fn entries(rows: &[Row]) -> (Vec<(u32, Range<usize>)>, bool) {
    let footer = rows
        .last()
        .is_some_and(|row| row.action == Some(Action::ClearAll));
    let body = rows.len() - usize::from(footer);
    let mut found: Vec<(u32, Range<usize>)> = Vec::new();

    for (index, row) in rows[..body].iter().enumerate() {
        if let Kind::Notice { id, .. } = row.kind {
            if let Some((_, range)) = found.last_mut() {
                range.end = index;
            }
            found.push((id, index..body));
        }
    }

    (found, footer)
}

fn ghost(row: &Row) -> Row {
    Row {
        action: None,
        ..row.clone()
    }
}

/// `fresh` rows from the service, with the entries that just vanished from `old` put back
/// in their places and set to leave, and the new entries set to arrive. Also returns where
/// each fresh row ended up.
pub(super) fn merge(
    old: &[Row],
    fresh: Vec<Row>,
    presence: &mut Presence,
    now: u64,
) -> (Vec<Row>, Vec<usize>) {
    let (before, old_footer) = entries(old);
    let (after, new_footer) = entries(&fresh);
    let places: std::collections::HashMap<_, _> = before
        .iter()
        .enumerate()
        .map(|(index, (id, _))| (*id, index))
        .collect();
    let live: std::collections::HashSet<_> = after.iter().map(|(id, _)| *id).collect();
    presence.cancel_exits(&live);
    let kept: Vec<bool> = before.iter().map(|(id, _)| live.contains(id)).collect();

    for (id, _) in &after {
        if !places.contains_key(id) {
            presence.enter(*id, now);
        }
    }

    let mut order = 0;
    for ((id, _), _) in before.iter().zip(&kept).filter(|(_, kept)| !**kept) {
        if !presence.is_leaving(*id) {
            presence.leave(*id, now, order);
            order += 1;
        }
    }

    // Each departing entry stays above the entry that followed it.
    let mut rows = Vec::with_capacity(old.len().max(fresh.len()));
    let mut map = vec![0; fresh.len()];
    let mut next = 0;

    for (id, range) in &after {
        if let Some(&at) = places.get(id)
            && at >= next
        {
            for (index, (_, range)) in before.iter().enumerate().take(at).skip(next) {
                if !kept[index] {
                    rows.extend(old[range.clone()].iter().map(ghost));
                }
            }
            next = at + 1;
        }
        for index in range.clone() {
            map[index] = rows.len();
            rows.push(fresh[index].clone());
        }
    }

    for (index, (_, range)) in before.iter().enumerate().skip(next) {
        if !kept[index] {
            rows.extend(old[range.clone()].iter().map(ghost));
        }
    }

    if new_footer {
        presence.take_footer();
        map[fresh.len() - 1] = rows.len();
        rows.push(fresh[fresh.len() - 1].clone());
    } else if old_footer && kept.iter().any(|kept| !kept) {
        // Clear all stays until the entries it removed are gone.
        presence.keep_footer();
        rows.push(old[old.len() - 1].clone());
    }

    (rows, map)
}

impl Options {
    /// `fresh` rows with the entries that just left kept for their exit, and `kept` moved
    /// to match; unchanged unless `active`.
    pub(super) fn with_departures(
        &mut self,
        fresh: Vec<Row>,
        kept: Option<usize>,
        active: bool,
    ) -> (Vec<Row>, Option<usize>) {
        if !active {
            return (fresh, kept);
        }

        let now = stilra_wlclient::monotonic_ns();
        let (rows, map) = merge(&self.rows, fresh, &mut self.history.presence, now);

        (rows, kept.map(|index| map[index]))
    }

    /// Drops the entries that finished leaving and starts the glide of the rest.
    pub fn settle_departures(&mut self, gone: &[u32], now: Instant) {
        let before = self.keyed_tops();
        let footer = self.history.presence.take_footer();
        let total = self.rows.len();
        let selected = self.selected;
        let presence = &self.history.presence;
        let gone_set: std::collections::HashSet<u32> = gone.iter().copied().collect();
        let mut index = 0;
        let mut dropped = 0;

        self.rows.retain(|_| {
            let drop = gone_set.contains(&presence.owner(index)) || footer && index + 1 == total;
            dropped += usize::from(drop && index < selected);
            index += 1;
            !drop
        });
        self.selected = selected.saturating_sub(dropped);

        if self
            .rows
            .get(self.selected)
            .is_none_or(|row| !row.selectable())
        {
            self.selected = self.first_selectable();
        }

        self.index_history();
        self.slide = slide::Slide::between(&before, &self.keyed_tops(), now);
    }
}

#[test]
fn fresh_footer_outlives_previous_exit() {
    let mut presence = Presence::default();
    presence.keep_footer();
    let footer = Row {
        label: String::new(),
        kind: Kind::Item,
        action: Some(Action::ClearAll),
        icon: None,
        secured: false,
        quiet: false,
        note: "".into(),
        active: false,
    };
    let (rows, _) = merge(&[], vec![footer], &mut presence, 0);
    assert_eq!(rows.len(), 1);
    assert!(!presence.take_footer());
}
