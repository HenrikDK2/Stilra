//! Choices for silent applications, from a slider change to the first stream.
use super::owner::{Processes, owner};
use super::{Apps, Choice, Fix, MAX_CHOICES, Running, Silent, same_entry};
use crate::Endpoint;
use stilra_pulse::{Kept, spread};

impl Apps {
    /// Uses up the choice made for the app of a new stream. `None` when there was none or the
    /// server took care of it.
    pub(super) fn choice_for(
        &mut self,
        stream: &Endpoint,
        processes: &impl Processes,
    ) -> Option<Fix> {
        if self.choices.is_empty() {
            return None;
        }

        let place = if let Some(index) = owner(&stream.app, &self.running, processes) {
            self.choices
                .iter()
                .position(|choice| choice.app.key == self.running[index].key)?
        } else {
            let apps: Vec<Running> = self
                .choices
                .iter()
                .map(|choice| choice.app.clone())
                .collect();
            owner(&stream.app, &apps, processes).or_else(|| {
                if self.memory.shared(&stream.app) {
                    return None;
                }

                self.choices
                    .iter()
                    .position(|choice| same_entry(choice.entry.as_ref(), stream.app.entry.as_ref()))
            })?
        };
        let choice = self.choices.remove(place);

        if choice.kept == Some(Kept::Yes) && choice.entry == stream.app.entry {
            return None;
        }

        // Without a level only the mute state was chosen.
        let volume: Vec<u32> = match choice.volume.as_slice() {
            [] => vec![],
            chosen => spread(chosen).take(stream.volume.len()).collect(),
        };
        let settled = !stream.unsettled
            && stream.muted == choice.muted
            && volume
                .iter()
                .zip(&stream.volume)
                .all(|(chosen, at)| chosen.abs_diff(*at) <= 1);

        (!settled).then_some(Fix {
            index: stream.index,
            volume,
            mute: (stream.unsettled || stream.muted != choice.muted).then_some(choice.muted),
        })
    }

    /// Levels for the server, once the slider is let go. An app that plays by now already has
    /// its level. Two apps under one name share the entry, so writing it would change both.
    pub(crate) fn unsent(&mut self) -> Vec<Silent> {
        let changed = std::mem::take(&mut self.unsent);
        let rows = self.rows.iter().filter(|row| changed.contains(&row.id));

        rows.filter(|row| {
            row.stream.is_none()
                && !self.memory.shared(&row.app)
                && !self.rows.iter().any(|other| {
                    other.slot.0 != row.slot.0
                        && row.app.entry.is_some()
                        && other.app.entry == row.app.entry
                })
        })
        .map(|row| {
            if let Some(choice) = self
                .choices
                .iter_mut()
                .find(|choice| choice.app.key == row.slot.0)
            {
                choice.kept = Some(Kept::No);
            }

            Silent {
                app: row.app.clone(),
                volume: row.volume.clone(),
                muted: row.muted,
            }
        })
        .collect()
    }

    /// Remembers a choice for the first stream before the slider is released.
    pub(super) fn choose(&mut self, id: u32) {
        let Some(row) = self.rows.iter().find(|row| row.id == id) else {
            return;
        };

        let app = self
            .running
            .iter()
            .find(|app| app.key == row.slot.0)
            .cloned()
            .unwrap_or_else(|| Running {
                key: row.slot.0.clone(),
                label: row.label.clone(),
                ..Running::default()
            });

        self.choices.retain(|choice| choice.app.key != app.key);
        if self.choices.len() == MAX_CHOICES {
            self.choices.remove(0);
        }
        self.choices.push(Choice {
            app,
            entry: row.app.entry.clone(),
            volume: row.volume.clone(),
            muted: row.muted,
            kept: None,
        });
    }
}
