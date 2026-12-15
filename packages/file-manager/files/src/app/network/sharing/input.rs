use super::*;
use crate::app::bindings;
use stilra_app::{
    text_field,
    ui::{Rect, Text, interact::PointerHit},
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};

pub(super) enum Effect {
    Close,
    Copy(Control, String),
    Submit(Box<Action>),
}

impl Sharing {
    fn choice_key(&mut self, event: KeyEvent, index: usize) {
        match event.sym {
            bindings::UP | bindings::DOWN => {
                let count = self.choice_count();
                let next = if event.sym == bindings::UP {
                    (index + count - 1) % count
                } else {
                    (index + 1) % count
                };
                self.choice = Some(next);
                if self.page == Page::AddPerson {
                    self.dropdown.window_mut().reveal(next, monotonic_ns());
                }
            }
            bindings::ENTER | 0x20 if !event.repeated => self.choose(index),
            bindings::ESC | bindings::TAB | bindings::ISO_LEFT_TAB => self.reset_pointer(),
            _ => {}
        }
    }

    pub(super) fn key(&mut self, event: KeyEvent) -> Option<Effect> {
        let now = monotonic_ns();
        self.focus.key(now);
        if let Some(index) = self.choice {
            self.choice_key(event, index);
            return None;
        }
        let focused = CONTROLS[self.focus.stop()];
        match event.sym {
            bindings::ESC if !event.repeated => return self.cancel(),
            bindings::TAB | bindings::ISO_LEFT_TAB => {
                let stops = CONTROLS.map(|c| self.enabled(c));
                self.focus
                    .tab(event.mods.reverse_tab(event.sym), |i| stops[i], now);
                if self.focus.stop() == Person as usize {
                    self.scroll.reveal(self.person, now);
                }
            }
            bindings::UP | bindings::DOWN if focused == Person && self.page == Page::Managed => {
                self.person = if event.sym == bindings::UP {
                    self.person.saturating_sub(1)
                } else {
                    (self.person + 1).min(self.people.len() - 1)
                };
                self.scroll.reveal(self.person, now);
            }
            bindings::LEFT | bindings::RIGHT if matches!(focused, Read | Write) => {
                let c = if event.sym == bindings::LEFT {
                    Read
                } else {
                    Write
                };
                self.focus.goto(c as usize, now);
                return self.activate(c);
            }
            bindings::LEFT | bindings::RIGHT if matches!(self.page, Page::Stop | Page::Revoke) => {
                let c = if event.sym == bindings::LEFT {
                    Secondary
                } else {
                    Primary
                };
                self.focus.goto(c as usize, now);
            }
            bindings::ENTER if !event.repeated => {
                return self.activate(if focused == Name { Primary } else { focused });
            }
            0x20 if !event.repeated && self.edit().is_none() => return self.activate(focused),
            99 if event.mods.ctrl() && self.edit().is_none() => {
                return self.activate(if matches!(focused, Enable | Remove) {
                    focused
                } else {
                    Address
                });
            }
            _ => {
                if let Some(field) = self.edit() {
                    text_field::key(field, event);
                }
            }
        }
        None
    }

    fn scroll_by(&mut self, event: PointerEvent) -> bool {
        if self.choice.is_some() {
            if self.page == Page::AddPerson {
                self.dropdown.window_mut().feed(|scroll| {
                    self.feed.apply(scroll, event);
                });
            }
        } else if self.page == Page::Managed && self.scroll.max() > 0 {
            self.scroll.feed(|scroll| {
                self.feed.apply(scroll, event);
            });
        } else {
            return false;
        }
        self.pointer = PointerFeedback::default();
        true
    }

    fn hit(&self, text: &mut Text, bounds: Rect, x: f64, y: f64) -> PointerHit<Target> {
        self.layout(text, bounds)
            .hit(self, text, (x as i32, y as i32))
            .map_or(PointerHit::None, |target| match target {
                Target::Button(Name) => PointerHit::Text,
                _ => PointerHit::Action(target),
            })
    }

    pub(super) fn retarget(
        &mut self,
        text: &mut Text,
        bounds: Rect,
        x: f64,
        y: f64,
    ) -> PointerHit<()> {
        if let Some(prompt) = &mut self.password {
            return prompt.retarget(bounds, x, y);
        }
        let hit = self.hit(text, bounds, x, y);
        self.pointer.track(hit.action(), monotonic_ns());
        cursor(hit)
    }

    pub(super) fn pointer(
        &mut self,
        text: &mut Text,
        bounds: Rect,
        event: PointerEvent,
    ) -> (PointerHit<Target>, bool, Option<Target>) {
        if matches!(event, PointerEvent::Scroll { .. }) {
            return (PointerHit::None, self.scroll_by(event), None);
        }
        let hit = event
            .position()
            .map_or(PointerHit::None, |(x, y)| self.hit(text, bounds, x, y));
        let now = monotonic_ns();
        let (changed, activated) = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                ..
            } => {
                if pressed && self.choice.is_none() {
                    let control = match hit {
                        PointerHit::Text => Some(Name),
                        PointerHit::Action(Target::Button(c)) => Some(c),
                        PointerHit::Action(Target::Person(_)) => Some(Person),
                        _ => None,
                    };
                    self.focus.pointer(control.map(|c| c as usize), now);
                }
                (true, self.pointer.button(hit, pressed, now).1)
            }
            _ => (self.pointer.track(hit.action(), now), None),
        };
        let edited = self
            .edit()
            .is_some_and(|field| text_field::pointer(field, text, event));
        (hit, changed || edited, activated)
    }

    pub(super) fn clicked(&mut self, target: Target) -> Option<Effect> {
        match target {
            Target::Button(c) => return self.activate(c),
            Target::Person(i) => {
                self.person = i;
                return self.activate(Person);
            }
            Target::Option(i) => self.choose(i),
            Target::Outside => self.reset_pointer(),
        }
        None
    }
}

fn cursor(hit: PointerHit<Target>) -> PointerHit<()> {
    match hit {
        PointerHit::Text => PointerHit::Text,
        PointerHit::Action(Target::Outside) => PointerHit::None,
        PointerHit::Action(_) => PointerHit::Action(()),
        _ => PointerHit::None,
    }
}

impl App {
    // Re-hit newly enabled controls and replacement cards without dispatching
    // input, moving keyboard focus or starting another action.
    pub(in crate::app::network) fn refresh_sharing_cursor(&mut self) {
        if self.seat.pointer_focus() != Some(crate::app::window::Role::Main) {
            return;
        }
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        let (x, y) = self.seat.position();
        let hit = dialog.retarget(&mut self.text, self.layout.full, x, y);
        self.seat.set_pointer_cursor(
            self.window.cursor_shapes.as_ref(),
            &self.window.shell.queue,
            stilra_app::pointer::shape(hit),
        );
    }

    pub(in crate::app::network) fn sharing_key(&mut self, event: KeyEvent) {
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        if let Some(prompt) = &mut dialog.password {
            let decision = prompt.key(event);
            self.password_decision(decision);
            return;
        }
        let effect = dialog.key(event);
        self.sharing_effect(effect);
        self.refresh_sharing_cursor();
    }

    pub(in crate::app::network) fn sharing_pointer(&mut self, event: PointerEvent) {
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        if let Some(prompt) = &mut dialog.password {
            let (hit, changed, decision) = prompt.pointer(&mut self.text, self.layout.full, event);
            if event.position().is_some() {
                self.seat.set_pointer_cursor(
                    self.window.cursor_shapes.as_ref(),
                    &self.window.shell.queue,
                    stilra_app::pointer::shape(hit),
                );
            }
            if changed || decision.is_some() {
                self.password_decision(decision);
            }
            return;
        }
        let (hit, changed, activated) = dialog.pointer(&mut self.text, self.layout.full, event);
        if event.position().is_some() {
            self.seat.set_pointer_cursor(
                self.window.cursor_shapes.as_ref(),
                &self.window.shell.queue,
                stilra_app::pointer::shape(cursor(hit)),
            );
        }
        if changed || activated.is_some() {
            let effect = activated.and_then(|target| dialog.clicked(target));
            self.sharing_effect(effect);
            if activated.is_some() || matches!(event, PointerEvent::Scroll { .. }) {
                self.refresh_sharing_cursor();
            }
        }
    }
    fn sharing_effect(&mut self, effect: Option<Effect>) {
        match effect {
            Some(Effect::Close) => self.close_network(),
            Some(Effect::Submit(action)) => self.request_sharing(*action),
            Some(Effect::Copy(c, value)) => {
                let copied = self.copy_clipboard_text(&value);
                if let Some(dialog) = self.network.active.sharing_mut() {
                    dialog.copied.set(c, copied, monotonic_ns());
                }
            }
            None => {}
        }
        self.invalidate();
    }
}
