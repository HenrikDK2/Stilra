//! Pointer input on the detail card and rail icons that open the dashboard.

use super::{CONTROLS, CardHit, Command, Hit, View, Zone, has_chevron, slot_of};
use crate::dashboard::details::{CardFocus, Kind};
use crate::dashboard::popup::Control;
use stilra_ui::interact::{Change, PointerHit};

impl crate::Screen {
    /// Tracks the card part under the pointer. True when the pointer is over the card,
    /// so the rows under it get no hover.
    pub fn hover_card(&mut self, position: Option<(f64, f64)>) -> bool {
        if self.options.control == Some(Control::Notifications) {
            self.options.history.pointer = position;
        }
        let over = self.track_card(position);
        if self.drawer_input.card_hit.and_then(CardHit::row).is_some()
            && self.options.focus != CardFocus::None
        {
            self.options.focus = CardFocus::None;
            self.damage_detail();
        }
        over
    }

    pub fn track_card(&mut self, position: Option<(f64, f64)>) -> bool {
        let position = position.filter(|&(x, y)| {
            !self.section_closing
                && self.drawer.is_some()
                && self.drawer_layout().glass.contains(x as i32, y as i32)
        });
        let hit = self
            .drawer_card()
            .zip(position)
            .filter(|(card, (x, y))| card.rect.contains(*x as i32, *y as i32))
            .map(|(card, (x, y))| card.hit(&self.options, x as i32, y as i32));

        let over = hit.is_some();
        let hit = hit.flatten();

        if hit.and_then(CardHit::row) != self.drawer_input.card_hit.and_then(CardHit::row) {
            self.damage_detail();
        }

        self.drawer_input.card_hit = hit;

        if self.drawer_input.card_pointer.track(
            hit.and_then(|hit| hit.pointer_hit().action()),
            stilra_wlclient::monotonic_ns(),
        ) {
            self.damage_detail();
        }

        over
    }

    /// Pointer moved over drawer control `index`.
    pub fn hover_drawer(&mut self, target: Option<Hit>) {
        let track =
            |hit: Hit| matches!(hit.zone, Zone::Track(_) | Zone::Seek(_)).then_some(hit.index);
        let title = |hit: Hit| hit.zone == Zone::MediaName;

        if self.drawer_input.hit.is_some_and(title) != target.is_some_and(title) {
            self.dirty[0] = true;
        }

        let from = self.drawer_input.hit.and_then(track);
        let to = target.and_then(track);

        if from != to {
            self.mark_drawer(Some(Change { from, to }));
        }

        self.drawer_input.hit = target;
        let before = self.drawer_input.pointer.hovered();
        let target = target.and_then(|hit| hit.pointer_hit().action());

        if self
            .drawer_input
            .pointer
            .track(target, stilra_wlclient::monotonic_ns())
        {
            self.mark_drawer(Some(Change {
                from: before.map(|hit| hit.index),
                to: target.map(|hit| hit.index),
            }));
        }
    }

    pub fn end_slider_drag(&mut self) -> bool {
        if self.playback.drag.take().is_some() {
            self.damage_media();
            return true;
        }

        if self.drawer_input.card_drag.take().is_some() {
            self.damage_detail();
            return true;
        }

        let Some((index, _)) = self.drawer_input.slider_drag.take() else {
            return false;
        };

        self.mark_drawer(Some(Change {
            from: Some(index),
            to: None,
        }));

        true
    }

    pub fn drag_card(&mut self, x: i32) -> bool {
        let Some((_, target, last)) = self.drawer_input.card_drag else {
            return false;
        };

        let Some(card) = self.drawer_card() else {
            return false;
        };

        // The held row can move when another application quits.
        let index = self
            .options
            .rows
            .iter()
            .position(|row| matches!(row.kind, Kind::Level(current, ..) if current == target));

        let Some(index) = index else {
            self.drawer_input.card_drag = None;
            return false;
        };

        if let Some((_, rect)) = card.rows(&self.options).find(|(row, _)| *row == index) {
            let percent = stilra_ui::widgets::Slider::percent_at(super::level_track(rect), x);

            if percent != last {
                self.drawer_input.card_drag = Some((index, target, percent));
                self.commands.push(Command::CardLevel(target, percent));
            }
        }

        true
    }

    /// Repaints the drawer controls a hover or focus move touched.
    pub fn mark_drawer(&mut self, change: Option<Change>) {
        let Some(rail) = &self.rail else { return };

        for index in change.into_iter().flat_map(Change::ids) {
            if self.drawer == Some(View::Section(Control::Media)) {
                self.dirty[0] = true;
            }

            let slot = if index < CONTROLS.len() { 4 + index } else { 2 };
            self.dirty[rail.widgets.len() + slot] = true;
        }
    }

    /// Routes a button edge through the current card or dashboard hit.
    pub fn drawer_button(&mut self, pressed: bool) {
        if pressed && self.options.control == Some(Control::Notifications) {
            self.options.history.stop();
        }
        let now = stilra_wlclient::monotonic_ns();
        let hit = self
            .drawer_input
            .card_hit
            .map_or(PointerHit::None, CardHit::pointer_hit);
        let (changed, action) = self.drawer_input.card_pointer.button(hit, pressed, now);

        if changed {
            self.damage_detail();
        }

        if let Some(hit) = action.or_else(|| {
            self.drawer_input
                .card_hit
                .filter(|hit| pressed && matches!(hit, CardHit::Level { .. }))
        }) {
            if let CardHit::Level {
                row,
                target,
                percent,
            } = hit
            {
                self.drawer_input.card_drag = Some((row, target, percent));
            }

            self.click_card(hit);
            return;
        }

        let hit = self
            .drawer_input
            .hit
            .map_or(PointerHit::None, Hit::pointer_hit);
        let before = self.drawer_input.pointer.hovered();
        let (changed, action) = self.drawer_input.pointer.button(hit, pressed, now);

        if changed {
            self.mark_drawer(Some(Change {
                from: before.map(|hit| hit.index),
                to: hit.action().map(|hit| hit.index),
            }));
        }

        if let Some(hit) = action.or_else(|| {
            self.drawer_input
                .hit
                .filter(|hit| pressed && matches!(hit.zone, Zone::Track(_) | Zone::Seek(_)))
        }) {
            if matches!(hit.zone, Zone::Track(_) | Zone::Seek(_)) {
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
            CardHit::AudioTab(applications) => {
                self.options.focus = CardFocus::None;
                self.audio_tab(applications);
                self.damage_detail();
            }
            CardHit::PasswordAnswer(submit) => self.answer_reply(submit),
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

    /// Wheel or touchpad over the card: scrolls its list, from any point inside the card
    /// (headings, gaps and sliders included). Sliders change only by drag, click or keys.
    /// Outside the card nothing scrolls here.
    pub fn scroll_card(
        &mut self,
        position: (f64, f64),
        event: stilra_wlclient::PointerEvent,
    ) -> bool {
        let (x, y) = (position.0 as i32, position.1 as i32);

        let Some(card) = self.drawer_card().filter(|card| card.rect.contains(x, y)) else {
            return false;
        };

        // The wheel moves the list from the first stroke; the selection stays put.
        if self.options.reply.is_some() || self.section_closing {
            return true;
        }
        if self.options.control == Some(Control::Notifications) {
            self.options.focus = CardFocus::None;
            self.options.history.input(card, event);
            self.hover_card(Some(position));
            self.damage_detail();
        } else if let stilra_wlclient::PointerEvent::Scroll { vertical, .. } = event
            && vertical != 0.0
        {
            self.options.scroll = Some(card.scrolled(&self.options, vertical > 0.));
            self.damage_detail();
        }

        true
    }

    /// Shows the clicked section using its existing dashboard row and detail card.
    pub fn open_from_rail(&mut self, control: Control) {
        let view = Some(View::Section(control));

        if self.drawer == view {
            if self.section_closing {
                self.section_closing = false;
                self.dirty[0] = true;
            } else {
                self.close_drawer();
            }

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
