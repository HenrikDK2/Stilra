//! Numbered layout slots with room for apps that have yet to map.

use super::{Desktop, WORKSPACES, Window, Workspace};
use crate::config::{App, MAX_TILE_SLOTS};
use crate::layout::{Layout, Rect, Zones};

const CAPACITY: usize = MAX_TILE_SLOTS as usize;

pub(super) struct Reservations {
    slots: u32,
    rects: [Rect; CAPACITY],
}

impl Desktop {
    /// Update vacant reservations and keep live placements at slots that still exist.
    pub fn configure_tile_slots(&mut self, apps: &[App]) {
        let mut configured = [0; WORKSPACES];

        for app in apps {
            if let (Some(workspace), Some(slot)) = (app.workspace, app.tile_slot) {
                configured[workspace] |= 1u32 << slot;
            }
        }

        for (index, slots) in configured.into_iter().enumerate() {
            let space = &mut self.spaces[index];

            if slots
                == space
                    .reservations
                    .as_ref()
                    .map_or(0, |current| current.slots)
            {
                continue;
            }

            if slots == 0 {
                space.reservations = None;
            } else {
                space
                    .reservations
                    .get_or_insert_with(|| {
                        Box::new(Reservations {
                            slots,
                            rects: [Rect::default(); CAPACITY],
                        })
                    })
                    .slots = slots;
            }

            for window in space
                .windows
                .iter_mut()
                .chain(space.minimized.iter_mut().map(|(_, w)| w))
            {
                if window
                    .reservation
                    .is_some_and(|slot| slots & (1u32 << slot) == 0)
                {
                    window.reservation = None;
                }
            }

            self.retile(index);
        }
    }

    /// Initial tile geometry when the rule's slot can still be claimed.
    pub fn reserved_opening(&self, rule: Option<&App>) -> Option<Rect> {
        let space = &self.spaces[rule?.workspace?];
        let slot = space.available_slot(rule)?;

        Some(space.reservations.as_ref()?.rects[usize::from(slot)])
    }
}

impl Workspace {
    pub(super) fn available_slot(&self, rule: Option<&App>) -> Option<u8> {
        let slot = rule?.tile_slot?;
        let reserved = self.reservations.as_ref()?;

        if reserved.slots & (1u32 << slot) == 0 {
            return None;
        }

        let taken = self
            .windows
            .iter()
            .chain(self.minimized.iter().map(|(_, window)| window))
            .any(|window| window.reservation == Some(slot));

        (!taken).then_some(slot)
    }
}

impl Reservations {
    pub(super) fn arrange(
        &mut self,
        zones: &mut Zones,
        layout: &Layout,
        area: Rect,
        scale: u32,
        tiles: &mut [Window],
    ) {
        let prefix = (u32::BITS - self.slots.leading_zeros()) as usize;
        let mut occupants = [None; CAPACITY];

        for (index, window) in tiles.iter().enumerate() {
            if let Some(slot) = window.reservation {
                occupants[usize::from(slot)] = Some(index);
            }
        }

        let ordinary_column = |index, window: &Window| {
            window
                .column
                .unwrap_or_else(|| layout.slot_column(prefix + index))
        };

        let ordinary = tiles.iter().filter(|window| window.reservation.is_none());
        let reserved_columns = (0..prefix).map(|slot| layout.slot_column(slot));
        zones.rebuild(
            layout,
            area,
            scale,
            reserved_columns.clone().chain(
                ordinary
                    .enumerate()
                    .map(|(index, window)| ordinary_column(index, window)),
            ),
        );

        for (slot, column) in reserved_columns.enumerate() {
            let rect = zones.next_row(column);
            self.rects[slot] = rect;

            if let Some(index) = occupants[slot] {
                tiles[index].rect = rect;
            }
        }

        for (index, window) in tiles
            .iter_mut()
            .filter(|window| window.reservation.is_none())
            .enumerate()
        {
            window.rect = zones.next_row(ordinary_column(index, window));
        }
    }
}
