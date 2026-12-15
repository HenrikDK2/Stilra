use std::path::{Path, PathBuf};

use crate::app::menu::MenuKind;
use stilra_app::ui::Rect;

use super::{Row, Sidebar, devices, places};

pub(in crate::app) enum Action {
    Open(PathBuf),
    Network,
    ShareFolder,
    Saved(String),
}

impl Sidebar {
    pub fn empty_trash_at(&self, area: Rect, at: (i32, i32)) -> bool {
        area.contains(at.0, at.1)
            && self.rows(area).any(|(rect, row)| {
                matches!(row, Row::Place(place) if place.trash_count.is_some_and(|count| count > 0))
                    && places::empty_button(rect).contains(at.0, at.1)
            })
    }

    pub fn can_empty_trash(&self) -> bool {
        self.places
            .iter()
            .any(|place| place.trash_count.is_some_and(|count| count > 0))
    }

    pub fn click(&mut self, area: Rect, at: (i32, i32), now: Option<u64>) -> Option<Action> {
        let index = self.cursor_at(area, at)?;
        self.activate_row(area, index, Some(at), now)
    }

    fn activate_row(
        &mut self,
        area: Rect,
        index: usize,
        at: Option<(i32, i32)>,
        now: Option<u64>,
    ) -> Option<Action> {
        let (rect, row) = self.rows(area).nth(index)?;
        match row {
            Row::Section(index, _) => {
                self.sections.toggle(index, now);
                None
            }
            Row::Place(place) | Row::Bookmark(place) => {
                place.available.then(|| Action::Open(place.path.clone()))
            }
            Row::Network => Some(Action::Network),
            Row::ShareFolder => Some(Action::ShareFolder),
            Row::Local(share) => Some(Action::Open(share.path.clone())),
            Row::Saved(saved) => Some(Action::Saved(saved.entry.location.uri().to_owned())),
            Row::Drive(drive) => {
                let rect = super::layout::child(rect);
                let at = at.unwrap_or((rect.x, rect.y + 12));
                let (path, request) = self.devices.click(drive, &self.spaces, rect, at);
                self.devices.queue(request);
                path.map(Action::Open)
            }
        }
    }

    pub fn context_target(&self, area: Rect, at: (i32, i32)) -> Option<(MenuKind, PathBuf)> {
        if !area.contains(at.0, at.1) {
            return None;
        }
        let (_, row) = self
            .rows(area)
            .find(|(rect, _)| rect.contains(at.0, at.1))?;

        // A shared folder can also be the root of a device. Preserve the row identity.
        match row {
            Row::Place(place) | Row::Bookmark(place) if place.available => Some((
                MenuKind::Place {
                    empty_trash: place.trash_count.is_some_and(|count| count > 0),
                },
                place.path.clone(),
            )),
            Row::Local(share) => {
                let kind = if self.network_actions == super::NetworkActions::All {
                    MenuKind::LocalShare
                } else {
                    MenuKind::Place { empty_trash: false }
                };
                Some((kind, share.path.clone()))
            }
            Row::Drive(drive) => Some((
                MenuKind::Device,
                devices::root(drive, &self.spaces)?.clone(),
            )),
            _ => None,
        }
    }

    pub fn drop_target(&self, area: Rect, at: (i32, i32)) -> Option<(Rect, &Path, bool)> {
        if !area.contains(at.0, at.1) {
            return None;
        }
        let (rect, row) = self
            .rows(area)
            .find(|(rect, _)| rect.contains(at.0, at.1))?;

        match row {
            Row::Place(place) | Row::Bookmark(place)
                if place.available && place.trash_count.is_none() =>
            {
                Some((
                    super::layout::child(rect).intersection(area),
                    &place.path,
                    false,
                ))
            }

            Row::Local(share) => Some((
                super::layout::child(rect).intersection(area),
                &share.path,
                false,
            )),
            Row::Drive(drive) => Some((
                super::layout::child(rect).intersection(area),
                devices::root(drive, &self.spaces)?,
                true,
            )),
            _ => None,
        }
    }

    pub fn keyboard_index(&self, area: Rect, requested: usize) -> usize {
        requested.min(self.rows(area).count().saturating_sub(1))
    }

    pub fn keyboard_target(
        &mut self,
        area: Rect,
        index: usize,
        now: Option<u64>,
    ) -> Option<Action> {
        self.activate_row(area, index, None, now)
    }

    pub fn empty_keyboard_target(&self, area: Rect, index: usize) -> bool {
        matches!(
            self.rows(area).nth(index),
            Some((_, Row::Place(place))) if place.trash_count.is_some_and(|count| count > 0)
        )
    }
}
