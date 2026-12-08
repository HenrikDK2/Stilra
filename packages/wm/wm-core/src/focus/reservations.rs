//! Numbered layout slots with room for apps that have yet to map.

use super::{Desktop, WORKSPACES, Window, Workspace};
use crate::config::{App, MAX_TILE_SLOTS};
use crate::layout::{Layout, Rect, Zones};

const CAPACITY: usize = MAX_TILE_SLOTS as usize;

#[derive(Clone)]
pub(super) struct Reservations {
    slots: u32,
    /// Slots claimed at least once since they were configured.
    used: u32,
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
                let reserved = space.reservations.get_or_insert_with(|| {
                    Box::new(Reservations {
                        slots,
                        used: 0,
                        rects: [Rect::default(); CAPACITY],
                    })
                });
                reserved.slots = slots;
                reserved.used &= slots;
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

    /// Initial tile geometry when the rule's slot can still be claimed in place.
    pub fn reserved_opening(&self, rule: Option<&App>) -> Option<Rect> {
        let space = &self.spaces[rule?.workspace?];
        let slot = space.available_slot(rule)?;
        let kept = space.kept_slots()?;
        let reserved = space.reservations.as_ref()?;

        (kept & (1u32 << slot) != 0).then(|| reserved.rects[usize::from(slot)])
    }

    /// Releases a window's slot claim; the vacated slot drops out of the layout.
    pub fn release_slot(&mut self, id: u32) {
        let Some(workspace) = self.workspace_of(id) else {
            return;
        };

        let space = &mut self.spaces[workspace];
        let Some(window) = space.windows.iter_mut().find(|window| window.id == id) else {
            return;
        };

        if window.reservation.take().is_some() {
            self.retile(workspace);
        }
    }
}

impl Workspace {
    pub(super) fn available_slot(&self, rule: Option<&App>) -> Option<u8> {
        let slot = rule?.tile_slot?;
        let reserved = self.reservations.as_ref()?;

        if reserved.slots & (1u32 << slot) == 0 {
            return None;
        }

        (self.claimed_slots() & (1u32 << slot) == 0).then_some(slot)
    }

    fn claimed_slots(&self) -> u32 {
        self.windows
            .iter()
            .chain(self.minimized.iter().map(|(_, window)| window))
            .filter_map(|window| window.reservation)
            .fold(0, |mask, slot| mask | 1u32 << slot)
    }

    /// Slots that keep a layout position, or `None` when the ordinary layout applies.
    pub(super) fn kept_slots(&self) -> Option<u32> {
        self.reservations.as_ref()?.kept(self.claimed_slots())
    }

    /// Lowest configured slot without an occupant whose reserved column is `column`.
    pub(super) fn vacant_slot_in(&self, layout: &Layout, column: usize) -> Option<u8> {
        let vacant = self.reservations.as_ref()?.slots & !self.claimed_slots();

        (0..MAX_TILE_SLOTS).find(|&slot| {
            vacant & (1u32 << slot) != 0 && layout.slot_column(usize::from(slot)) == column
        })
    }

    /// Records that a slot has been claimed at least once.
    pub(super) fn mark_used(&mut self, slot: Option<u8>) {
        if let (Some(slot), Some(reserved)) = (slot, self.reservations.as_mut()) {
            reserved.used |= 1u32 << slot;
        }
    }
}

impl Reservations {
    /// Claimed and never-used slots keep their order with unconfigured gaps
    /// below them. A slot vacated after a claim drops out; once no never-used
    /// slot remains beside a vacated one, the ordinary layout takes over.
    fn kept(&self, claimed: u32) -> Option<u32> {
        let vacated = self.slots & self.used & !claimed;
        let fresh = self.slots & !self.used & !claimed;

        if vacated != 0 && fresh == 0 {
            return None;
        }

        let prefix = u32::BITS - (claimed | fresh).leading_zeros();
        let below = u32::MAX.checked_shr(u32::BITS - prefix).unwrap_or(0);

        Some(below & !vacated)
    }
}

impl Workspace {
    /// Places kept slots at consecutive layout positions, then unclaimed windows.
    pub(super) fn arrange_reserved(&mut self, kept: u32, layout: &Layout) {
        let (area, scale, tile_count) = (self.area, self.gap_scale, self.tiled());
        let Some(reserved) = self.reservations.as_mut() else {
            return;
        };

        let zones: &mut Zones = &mut self.zones;
        let tiles = &mut self.windows[..tile_count];
        let count = kept.count_ones() as usize;
        let mut occupants = [None; CAPACITY];

        for (index, window) in tiles.iter().enumerate() {
            if let Some(slot) = window.reservation {
                occupants[usize::from(slot)] = Some(index);
            }
        }

        let ordinary_column = |index, window: &Window| {
            window
                .column
                .unwrap_or_else(|| layout.slot_column(count + index))
        };

        let ordinary = tiles.iter().filter(|window| window.reservation.is_none());
        zones.rebuild(
            layout,
            area,
            scale,
            (0..count)
                .map(|position| layout.slot_column(position))
                .chain(
                    ordinary
                        .enumerate()
                        .map(|(index, window)| ordinary_column(index, window)),
                ),
        );

        let kept_slots = (0..CAPACITY).filter(|slot| kept & (1u32 << slot) != 0);

        for (position, slot) in kept_slots.enumerate() {
            let rect = zones.next_row(layout.slot_column(position));
            reserved.rects[slot] = rect;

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
