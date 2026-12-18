use super::{Focus, Hit, Line, Sharing, choices::Effect};
use crate::app::bindings;
use stilra_app::{
    text_field,
    ui::{
        Rect, Scale, Text,
        interact::PointerHit,
        widgets::{MenuAction, back_target},
    },
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};
use stilra_sys::time::monotonic_ns;

impl Sharing {
    /// Switch, focusable lines and footer buttons, in Tab order.
    pub(super) fn stops(&self, text: &mut Text, bounds: Rect) -> Vec<Focus> {
        let placed = self.place(text, bounds);
        let mut stops = Vec::new();
        if self.switch(placed.area).is_some() && self.question.is_none() {
            stops.push(Focus::Switch);
        }
        if self.question.is_none() || self.page.is_some() {
            stops.extend(
                placed
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(index, (_, line))| line.focusable() && placed.reachable(*index))
                    .map(|(index, _)| Focus::Line(index)),
            );
        }
        if placed.buttons.is_some() {
            stops.extend([Focus::Button(0), Focus::Button(1)]);
        }
        stops
    }

    fn step(&mut self, text: &mut Text, bounds: Rect, back: bool, lines_only: bool) {
        let stops: Vec<_> = self
            .stops(text, bounds)
            .into_iter()
            .filter(|f| !lines_only || matches!(f, Focus::Line(_)))
            .collect();
        if stops.is_empty() {
            return;
        }
        let at = stops.iter().position(|f| *f == self.focus);
        let next = match (at, back) {
            (None, _) => 0,
            (Some(i), false) => (i + 1) % stops.len(),
            (Some(i), true) => (i + stops.len() - 1) % stops.len(),
        };
        self.focus = stops[next];
    }

    fn activate(&mut self, focus: Focus) -> Option<Effect> {
        match focus {
            Focus::Switch => self.toggle(),
            Focus::Line(index) => self.activate_line(index),
            Focus::Button(index) => self.answer(index == 1),
        }
    }

    fn escape(&mut self) -> Option<Effect> {
        if self.popup.take().is_some() {
        } else if self.question.is_some() {
            self.question = None;
            self.settle_focus();
        } else if self.name.take().is_some() || self.page.take().is_some() {
            self.settle_focus();
        } else {
            return Some(Effect::Close);
        }
        None
    }

    fn popup_key(
        &mut self,
        text: &mut Text,
        scale: Scale,
        bounds: Rect,
        event: KeyEvent,
    ) -> Option<Effect> {
        let placed = self.place(text, bounds);
        let area = self.popup_area(text, scale, &placed, bounds)?;
        let popup = self.popup.as_ref()?;
        let items = self.items(&popup.kind);
        let kind = popup.kind.clone();
        let action = self
            .popup
            .as_mut()?
            .menu
            .key_popup(area, event.key, items.len(), |i| items[i].popup());
        match action {
            MenuAction::Activate(index) => self.choose(kind, items.get(index)?.choice.clone()),
            MenuAction::Close => {
                self.popup = None;
                None
            }
            _ => None,
        }
    }

    pub(super) fn key(
        &mut self,
        text: &mut Text,
        scale: Scale,
        bounds: Rect,
        event: KeyEvent,
    ) -> Option<Effect> {
        if event.sym == bindings::ESC {
            return if event.repeated { None } else { self.escape() };
        }
        if self.popup.is_some() {
            return self.popup_key(text, scale, bounds, event);
        }
        let field = self.edit().is_some();
        match event.sym {
            bindings::TAB | bindings::ISO_LEFT_TAB => {
                self.step(text, bounds, event.mods.reverse_tab(event.sym), false);
            }
            bindings::UP | bindings::DOWN => {
                self.step(text, bounds, event.sym == bindings::UP, true);
            }
            bindings::LEFT | bindings::RIGHT if matches!(self.focus, Focus::Button(_)) => {
                self.focus = Focus::Button(usize::from(event.sym == bindings::RIGHT));
            }
            bindings::ENTER if !event.repeated => return self.activate(self.focus),
            0x20 if !event.repeated && !field => return self.activate(self.focus),
            99 if event.mods.ctrl() && !field => {
                let line = self.focus_line()?;
                if matches!(
                    self.lines().get(line),
                    Some(
                        Line::Property(..) | Line::Network(..) | Line::Account(_) | Line::Secret(_)
                    )
                ) {
                    return self.activate_line(line);
                }
            }
            _ => {
                if let Some(edit) = self.edit() {
                    text_field::key(edit, event);
                }
            }
        }
        None
    }

    pub(super) fn hit(
        &self,
        text: &mut Text,
        scale: Scale,
        bounds: Rect,
        (x, y): (i32, i32),
    ) -> PointerHit<Hit> {
        let placed = self.place(text, bounds);
        if let Some(popup) = &self.popup {
            let Some(area) = self.popup_area(text, scale, &placed, bounds) else {
                return PointerHit::None;
            };
            let items = self.items(&popup.kind);
            let index = (0..items.len()).find(|&i| {
                items[i].tone != super::menus::Tone::Heading
                    && popup
                        .menu
                        .popup_row(area, i, |i| items[i].popup())
                        .contains(x, y)
            });
            return PointerHit::Action(index.map_or(Hit::Outside, Hit::Item));
        }
        if !placed.area.contains(x, y) {
            return PointerHit::Action(Hit::Outside);
        }
        if self.pending.is_some() {
            return PointerHit::None;
        }
        if let Some(switch) = self.switch(placed.area)
            && self.question.is_none()
            && switch.contains(x, y)
        {
            return PointerHit::Action(Hit::Switch);
        }
        if let Some(index) = placed
            .buttons
            .and_then(|b| b.iter().position(|r| r.contains(x, y)))
        {
            return PointerHit::Action(Hit::Button(index));
        }
        for (index, (row, line)) in placed.rows.iter().enumerate() {
            let target = match line {
                Line::Back(_) => back_target(placed.area),
                Line::Available(_)
                | Line::Here(..)
                | Line::Person { .. }
                | Line::Device { .. }
                | Line::Banned(..) => placed.choice(index),
                Line::Field if row.contains(x, y) => return PointerHit::Text,
                line if line.focusable() => *row,
                _ => continue,
            };
            if target.contains(x, y)
                && placed.reachable(index)
                && (self.question.is_none() || self.page.is_some())
            {
                return PointerHit::Action(Hit::Line(index));
            }
        }
        PointerHit::None
    }

    pub(super) fn pointer(
        &mut self,
        text: &mut Text,
        scale: Scale,
        bounds: Rect,
        event: PointerEvent,
    ) -> (PointerHit<Hit>, bool, Option<Effect>) {
        let hit = event.position().map_or(PointerHit::None, |(x, y)| {
            self.hit(text, scale, bounds, (x as i32, y as i32))
        });
        let now = monotonic_ns();
        let (changed, activated) = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                ..
            } => self.pointer.button(hit, pressed, now),
            _ => (self.pointer.track(hit.action(), now), None),
        };
        let menu = self.hover_menu(text, scale, bounds, event.position());
        let edited = self
            .edit()
            .is_some_and(|field| text_field::pointer(field, text, event));
        let effect = activated.and_then(|target| self.clicked(target));
        (
            hit,
            changed || menu || edited || activated.is_some(),
            effect,
        )
    }

    /// Keep the open menu's own hover in step with the pointer.
    fn hover_menu(
        &mut self,
        text: &mut Text,
        scale: Scale,
        bounds: Rect,
        at: Option<(f64, f64)>,
    ) -> bool {
        let Some(popup) = &self.popup else {
            return false;
        };
        let items = self.items(&popup.kind);
        let placed = self.place(text, bounds);
        let Some(area) = self.popup_area(text, scale, &placed, bounds) else {
            return false;
        };
        let at = at.map(|(x, y)| (x as i32, y as i32));
        self.popup.as_mut().is_some_and(|p| {
            p.menu
                .hover_popup(area, at, items.len(), |i| items[i].popup())
        })
    }

    fn clicked(&mut self, hit: Hit) -> Option<Effect> {
        match hit {
            Hit::Outside if self.popup.take().is_some() => None,
            Hit::Outside => Some(Effect::Close),
            Hit::Item(index) => {
                let popup = self.popup.as_ref()?;
                let choice = self.items(&popup.kind).get(index)?.choice.clone();
                self.choose(popup.kind.clone(), choice)
            }
            Hit::Switch => {
                self.focus = Focus::Switch;
                self.toggle()
            }
            Hit::Button(index) => self.answer(index == 1),
            Hit::Line(index) => self.activate_line(index),
        }
    }
}
