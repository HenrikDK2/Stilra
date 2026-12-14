use files_ops::network::Location;
use stilra_app::ui::{
    Brush, Rect, Scale, Text,
    interact::State,
    widgets::{Breadcrumb, Button, Crumb},
};

use super::{Dialog, Focus, Target};

#[derive(Default)]
pub(super) struct Navigation {
    crumbs: Breadcrumb<Location>,
    selected: usize,
}

impl Navigation {
    pub fn layout(&mut self, location: &Location, area: Rect, text: &mut Text, scale: Scale) {
        let selected = self
            .crumbs
            .regions()
            .last()
            .filter(|(_, current)| *current == location)
            .and_then(|_| self.destination(self.selected, location))
            .cloned();
        let ancestors: Vec<_> =
            std::iter::successors(Some(location.clone()), Location::parent).collect();
        self.crumbs
            .layout(area, scale, text, ancestors.iter(), |location| {
                Crumb::Text(location.label().into())
            });
        let destinations: Vec<_> = self.destinations(location).collect();
        self.selected = destinations
            .iter()
            .find(|(_, _, location)| Some(*location) == selected.as_ref())
            .or_else(|| destinations.last())
            .map_or(0, |(index, _, _)| *index);
    }

    pub(super) fn destinations<'a>(
        &'a self,
        current: &'a Location,
    ) -> impl Iterator<Item = (usize, Rect, &'a Location)> {
        self.crumbs
            .regions()
            .enumerate()
            .filter(move |(_, (_, location))| *location != current)
            .map(|(index, (area, location))| (index, area, location))
    }

    pub fn selected(&self, current: &Location) -> Option<usize> {
        self.destination(self.selected, current)
            .map(|_| self.selected)
    }

    pub fn destination(&self, index: usize, current: &Location) -> Option<&Location> {
        self.crumbs
            .regions()
            .nth(index)
            .filter(|(_, location)| *location != current)
            .map(|(_, location)| location)
    }

    pub fn hit(&self, current: &Location, x: i32, y: i32) -> Option<usize> {
        self.destinations(current)
            .find(|(_, area, _)| area.contains(x, y))
            .map(|(index, _, _)| index)
    }

    pub fn select(&mut self, index: usize) {
        self.selected = index;
    }

    pub fn step(&mut self, current: &Location, delta: isize) {
        let destinations: Vec<_> = self
            .destinations(current)
            .map(|(index, _, _)| index)
            .collect();
        let Some(index) = destinations
            .iter()
            .position(|&index| index == self.selected)
        else {
            return;
        };
        let next = index
            .saturating_add_signed(delta)
            .min(destinations.len().saturating_sub(1));
        self.selected = destinations[next];
    }

    pub fn paint(&self, brush: &mut Brush, dialog: &Dialog) {
        for (index, area, _) in self.destinations(&dialog.location) {
            let focus = if index == self.selected {
                dialog.focus.amount(Focus::Location as usize, dialog.sample)
            } else {
                0.0
            };
            Button::flat_tile(area)
                .radius(5)
                .focus_amount(focus)
                .pointer_tint(
                    dialog
                        .pointer
                        .amount(Target::Location(index), dialog.sample),
                )
                .paint(brush, State::default());
        }

        self.crumbs.paint(brush, dialog.sample, None);
    }
}
