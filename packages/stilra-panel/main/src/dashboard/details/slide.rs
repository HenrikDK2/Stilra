//! Slide of detail rows that changed place, for example the default device moving to the top.

use std::time::Instant;

/// Time the rows take to settle at motion speed 1.
const DURATION_MS: u64 = 200;

/// Rows moving from where they were to where the list now puts them.
#[derive(Default)]
pub struct Slide {
    /// Per new row: how far above (negative) or below (positive) it started, in pixels.
    from: Vec<i32>,
    start: Option<Instant>,
    /// Eased share of the way still to go, 1 at the start and 0 when settled.
    left: f32,
}

impl Slide {
    /// Starts a slide when rows with the same key (`old`) now sit at other tops (`new`).
    /// A row without a key match appears in place.
    pub fn between<K: Eq + std::hash::Hash>(
        old: &[(K, i32)],
        new: &[(K, i32)],
        now: Instant,
    ) -> Self {
        let mut positions = std::collections::HashMap::with_capacity(old.len());
        for (key, top) in old.iter().rev() {
            positions.entry(key).or_insert_with(Vec::new).push(*top);
        }

        let from: Vec<i32> = new
            .iter()
            .map(|(key, top)| {
                positions
                    .get_mut(key)
                    .and_then(Vec::pop)
                    .map_or(0, |old| old - top)
            })
            .collect();

        if from.iter().all(|offset| *offset == 0) {
            return Self::default();
        }

        Self {
            from,
            start: Some(now),
            left: 1.,
        }
    }

    /// Vertical shift of new row `index` now.
    pub fn offset(&self, index: usize) -> i32 {
        self.from
            .get(index)
            .map_or(0, |from| (*from as f32 * self.left).round() as i32)
    }

    pub fn moving(&self) -> bool {
        self.start.is_some()
    }

    /// Advances to `now`; true while another frame is needed. Without `animate` the rows
    /// jump to their places.
    pub fn step(&mut self, now: Instant, animate: bool) -> bool {
        let Some(start) = self.start else {
            return false;
        };

        let duration = crate::dashboard::drawer::motion_time(DURATION_MS);
        let elapsed = now.saturating_duration_since(start);

        if !animate || elapsed >= duration {
            *self = Self::default();
            return false;
        }

        let t = elapsed.as_secs_f32() / duration.as_secs_f32();
        // Ease out cubic, like the card height.
        self.left = (1. - t).powi(3);

        true
    }
}

#[test]
fn matching_reversed_keys_scales_linearly() {
    use std::cell::Cell;
    #[derive(Eq)]
    struct Key<'a>(usize, &'a Cell<usize>);
    impl std::hash::Hash for Key<'_> {
        fn hash<H: std::hash::Hasher>(&self, hasher: &mut H) {
            self.0.hash(hasher)
        }
    }
    impl PartialEq for Key<'_> {
        fn eq(&self, other: &Self) -> bool {
            self.1.set(self.1.get() + 1);
            self.0 == other.0
        }
    }
    let comparisons = Cell::new(0);
    let rows = |reverse: bool| {
        (0..256)
            .map(|i| {
                (
                    Key(if reverse { 255 - i } else { i }, &comparisons),
                    i as i32,
                )
            })
            .collect::<Vec<_>>()
    };
    let slide = Slide::between(&rows(false), &rows(true), stilra_sys::time::instant());
    assert_eq!(slide.offset(0), 255);
    assert!(
        comparisons.get() < 256 * 4,
        "{} comparisons",
        comparisons.get()
    );
}

#[derive(Eq, PartialEq, Hash)]
pub(super) enum RowKey {
    Notice(u32, usize),
    Output(String),
    Input(String),
    Level(super::LevelTarget),
    Heading(usize),
}
impl RowKey {
    pub(super) fn for_row(row: &super::Row, owner: Option<(u32, usize)>, index: usize) -> Self {
        if let Some((id, start)) = owner {
            return Self::Notice(id, index - start);
        }

        match &row.action {
            Some(super::Action::Output(name)) => Self::Output(name.clone()),
            Some(super::Action::Input(name)) => Self::Input(name.clone()),
            _ => match row.kind {
                super::Kind::Level(target, ..) => Self::Level(target),
                _ => Self::Heading(index),
            },
        }
    }
}

impl super::Options {
    /// Each row's identity and top within the list, to tell where rows moved.
    pub(super) fn keyed_tops(&self) -> Vec<(RowKey, i32)> {
        let mut owner = None;
        crate::dashboard::drawer::row_tops(self)
            .into_iter()
            .zip(&self.rows)
            .enumerate()
            .map(|(index, (top, row))| {
                if let super::Kind::Notice { id, .. } = row.kind {
                    owner = Some((id, index));
                }
                (RowKey::for_row(row, owner, index), top)
            })
            .collect()
    }
}
