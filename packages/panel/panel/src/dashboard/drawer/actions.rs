//! Pointer input on the detail card and rail icons that open the dashboard.

use super::{CONTROLS, CardHit, Command, Hit, View, Zone, has_chevron, has_switch, slot_of};
use crate::details::Kind;
use crate::popup::Control;
use stilra_ui::interact::{Change, PointerHit};

/// Level change of one scroll notch on an application volume row, in percent.
const STEP: i16 = 5;

impl crate::Screen {
    /// Tracks the card part under the pointer. True when the pointer is over the card,
    /// so the rows under it get no hover.
    pub fn hover_card(&mut self, position: Option<(f64, f64)>) -> bool {
        let control = self.expand.slot.map(|slot| CONTROLS[slot]);
        let hit = self
            .drawer_card()
            .zip(position)
            .filter(|(card, (x, y))| card.rect.contains(*x as i32, *y as i32))
            .map(|(card, (x, y))| card.hit(&self.options, x as i32, y as i32))
            .map(|hit| {
                hit.filter(|hit| *hit != CardHit::Switch || control.is_some_and(has_switch))
            });

        let over = hit.is_some();
        let hit = hit.flatten();

        if hit.and_then(CardHit::row) != self.card_hit.and_then(CardHit::row) {
            self.damage_detail();
        }

        if hit.is_some_and(|hit| hit.row().is_some()) && self.options.keyboard {
            self.options.keyboard = false;
            self.damage_detail();
        }

        self.card_hit = hit;

        if self.card_pointer.track(
            hit.and_then(|hit| hit.pointer_hit().action()),
            stilra_wlclient::monotonic_ns(),
        ) {
            self.damage_detail();
        }

        over
    }

    /// Pointer moved over drawer control `index`.
    pub fn hover_drawer(&mut self, target: Option<Hit>) {
        let track = |hit: Hit| matches!(hit.zone, Zone::Track(_)).then_some(hit.index);
        let from = self.drawer_click.and_then(track);
        let to = target.and_then(track);

        if from != to {
            self.mark_drawer(Some(Change { from, to }));
        }

        self.drawer_click = target;
        let before = self.drawer_pointer.hovered();
        let target = target.and_then(|hit| hit.pointer_hit().action());

        if self
            .drawer_pointer
            .track(target, stilra_wlclient::monotonic_ns())
        {
            self.mark_drawer(Some(Change {
                from: before.map(|hit| hit.index),
                to: target.map(|hit| hit.index),
            }));
        }
    }

    pub fn end_slider_drag(&mut self) -> bool {
        let Some((index, _)) = self.slider_drag.take() else {
            return false;
        };

        self.mark_drawer(Some(Change {
            from: Some(index),
            to: None,
        }));

        true
    }

    /// Repaints the drawer controls a hover or focus move touched.
    pub fn mark_drawer(&mut self, change: Option<Change>) {
        let Some(rail) = &self.rail else { return };

        for index in change.into_iter().flat_map(Change::ids) {
            let slot = if index < CONTROLS.len() { 4 + index } else { 2 };
            self.dirty[rail.widgets.len() + slot] = true;
        }
    }

    /// Routes a button edge through the current card or dashboard hit.
    pub fn drawer_button(&mut self, pressed: bool) {
        let now = stilra_wlclient::monotonic_ns();
        let hit = self.card_hit.map_or(PointerHit::None, CardHit::pointer_hit);
        let (changed, action) = self.card_pointer.button(hit, pressed, now);

        if changed {
            self.damage_detail();
        }

        if let Some(hit) = action.or_else(|| {
            self.card_hit
                .filter(|hit| pressed && matches!(hit, CardHit::Level { .. }))
        }) {
            self.click_card(hit);
            return;
        }

        let hit = self.drawer_click.map_or(PointerHit::None, Hit::pointer_hit);
        let before = self.drawer_pointer.hovered();
        let (changed, action) = self.drawer_pointer.button(hit, pressed, now);

        if changed {
            self.mark_drawer(Some(Change {
                from: before.map(|hit| hit.index),
                to: hit.action().map(|hit| hit.index),
            }));
        }

        if let Some(hit) = action.or_else(|| {
            self.drawer_click
                .filter(|hit| pressed && matches!(hit.zone, Zone::Track(_)))
        }) {
            if matches!(hit.zone, Zone::Track(_)) {
                self.mark_drawer(Some(Change {
                    from: None,
                    to: Some(hit.index),
                }));
            }

            self.activate_control(hit.index, Some(hit.zone));
        }
    }

    /// Click on the card: the switch toggles the service, a row runs its action, an
    /// application track sets that volume.
    pub fn click_card(&mut self, hit: CardHit) {
        let Some(control) = self.expand.slot.map(|slot| CONTROLS[slot]) else {
            return;
        };

        match hit {
            CardHit::Switch => {
                let target = match control {
                    Control::Notifications => Control::Dnd,
                    control => control,
                };

                self.commands.push(Command::Activate(target));
            }
            CardHit::Row(row) => {
                self.options.selected = row;
                self.choose();
            }
            CardHit::PairingAnswer(accept) => self.answer_pairing(accept),
            CardHit::Level {
                target, percent, ..
            } => self.commands.push(Command::CardLevel(target, percent)),
            CardHit::Mute { target, muted, .. } => {
                self.commands.push(Command::CardMute(target, !muted))
            }
        }
    }

    /// Wheel over an application volume row: one notch up or down.
    pub fn scroll_card(&mut self, direction: i8) -> bool {
        if let Some(CardHit::Row(_)) = self.card_hit {
            if self.options.reply.is_none() {
                self.options.selected = self.options.step(self.options.selected, direction < 0);
                self.damage_detail();
            }

            return true;
        }

        let Some(CardHit::Level { row, target, .. }) = self.card_hit else {
            return false;
        };

        if let Some(Kind::Level(current, percent, _)) =
            self.options.rows.get(row).map(|row| row.kind)
            && current == target
        {
            let level = (i16::from(percent) + STEP * i16::from(direction)).clamp(0, 100);

            self.commands.push(Command::CardLevel(target, level as u8));
        }

        true
    }

    /// Shows the clicked section using its existing dashboard row and detail card.
    pub fn open_from_rail(&mut self, control: Control) {
        let view = Some(View::Section(control));

        if self.drawer == view {
            self.close_drawer();
            return;
        }

        self.set_drawer(view);

        if has_chevron(control)
            && let Some(slot) = slot_of(control)
        {
            self.drawer_detail(slot);
        }
    }
}
