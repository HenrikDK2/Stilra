//! Pointer input on the detail card and rail icons that open the dashboard.

use super::{CONTROLS, CardHit, Command, has_chevron, has_switch, slot_of};
use crate::details::Kind;
use crate::popup::{Control, Detail};
use stilra_panel_protocol::panel::wm_panel_v1::Origin;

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

        over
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

    /// Opens Quick Settings from a rail status icon, expanding its detail or focusing media.
    pub fn open_from_rail(&mut self, control: Control) {
        let detail = Detail::Status(control);
        let card = slot_of(control).is_some_and(|slot| has_chevron(CONTROLS[slot]));

        if self.drawer.is_some()
            && control != Control::Media
            && (!card || self.detail == Some(detail))
        {
            self.close_drawer();
            return;
        }

        if self.drawer.is_none() {
            self.set_drawer(Some(Origin::Status));
        }

        if control == Control::Media {
            if let Some(Detail::Status(open)) = self.detail
                && let Some(slot) = slot_of(open)
            {
                self.drawer_detail(slot);
            }

            let change = self.drawer_focus.set(Some(super::tiles::MEDIA));
            self.mark_drawer(change);
        } else if card && let Some(slot) = slot_of(control) {
            self.drawer_detail(slot);
        }
    }
}
