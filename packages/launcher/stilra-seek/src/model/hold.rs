//! Results wait, for at most the shared first-frame limit, until the artwork of the rows
//! in view has loaded, so a row never shows its built-in glyph before the theme's icon.

use super::Seek;
use crate::view::MAX_ROWS;
use stilra_app::result_artwork::{Hold, Source};
use stilra_desktop::search::Matches;

pub(super) struct Held {
    matches: Matches,
    hold: Hold,
}

fn visible_sources(matches: &Matches) -> Vec<Source> {
    matches
        .apps
        .iter()
        .take(MAX_ROWS)
        .map(|app| Source::App {
            id: app.id.clone(),
            icon: app.icon.clone(),
        })
        .collect()
}

impl Seek<'_> {
    /// Gives `matches` back when their visible app rows have artwork; otherwise keeps them
    /// aside, replacing earlier held matches without restarting the wait.
    pub(super) fn hold_for_art(&mut self, matches: Matches, now: u64) -> Option<Matches> {
        if visible_sources(&matches)
            .iter()
            .all(|source| self.art.has(source))
        {
            self.held = None;
            return Some(matches);
        }

        let hold = self.held.take().map_or_else(
            || {
                let mut hold = Hold::default();
                hold.request(now);
                hold
            },
            |held| held.hold,
        );
        self.held = Some(Held { matches, hold });

        None
    }

    /// Artwork the held matches need, to load before anything else.
    pub(super) fn held_sources(&self) -> Vec<Source> {
        self.held
            .as_ref()
            .map(|held| visible_sources(&held.matches))
            .unwrap_or_default()
    }

    /// Shows the held matches once their artwork arrived or the wait ended.
    pub(super) fn release_held(&mut self, now: u64) {
        let Some(held) = self.held.take() else {
            return;
        };

        if held.matches.generation != self.generation {
            return;
        }

        let loaded = visible_sources(&held.matches)
            .iter()
            .all(|source| self.art.has(source));

        if loaded || held.hold.ready(now) {
            self.receive_matches(held.matches, now);
        } else {
            self.held = Some(held);
        }
    }

    pub(super) fn held_due(&self, now: u64) -> Option<u64> {
        self.held.as_ref()?.hold.due(now)
    }
}
