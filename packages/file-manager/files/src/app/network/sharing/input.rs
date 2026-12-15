use stilra_app::{
    text_field,
    ui::{Rect, Text, interact::PointerHit},
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};

use super::*;
use crate::app::bindings;

pub(super) enum Effect {
    Close,
    Copy(String),
    Submit(Action),
}

impl Sharing {
    fn cancel(&mut self) -> Option<Effect> {
        if self
            .pending
            .as_ref()
            .is_some_and(|action| !matches!(action, Action::Inspect))
        {
            return None;
        }
        if self.confirming {
            self.confirming = false;
            self.reset_focus(Primary);
            return None;
        }
        Some(Effect::Close)
    }

    pub(super) fn activate(&mut self, control: Control) -> Option<Effect> {
        if !self.enabled(control) {
            return None;
        }
        match control {
            Content if self.creating() => None,
            Content => Some(Effect::Copy(self.address()?)),
            Secondary if self.confirming || self.share().is_none() => self.cancel(),
            Secondary => {
                self.confirming = true;
                self.reset_focus(Secondary);
                self.focus.key(monotonic_ns());
                None
            }
            Primary if self.confirming => {
                let share = self.share().filter(|s| s.owned)?;
                Some(Effect::Submit(Action::Stop(share.name.clone())))
            }
            Primary if self.creating() => {
                Some(Effect::Submit(Action::Create(self.name.value().into())))
            }
            Primary if self.failure.is_some() => Some(Effect::Submit(Action::Inspect)),
            Primary => Some(Effect::Close),
        }
    }

    pub(super) fn key(&mut self, event: KeyEvent) -> Option<Effect> {
        let now = monotonic_ns();
        self.focus.key(now);
        let focused = CONTROLS[self.focus.stop()];
        match event.sym {
            bindings::ESC if !event.repeated => return self.cancel(),
            bindings::TAB | 0xfe20 => {
                let stops = CONTROLS.map(|c| self.enabled(c));
                self.focus
                    .tab(event.mods.shift() || event.sym == 0xfe20, |i| stops[i], now);
            }
            bindings::LEFT | bindings::RIGHT if self.confirming && self.pending.is_none() => {
                let target = if event.sym == bindings::LEFT {
                    Secondary
                } else {
                    Primary
                };
                self.focus.goto(target as usize, now);
            }
            bindings::ENTER if !event.repeated => {
                let control = if focused == Content && self.creating() {
                    Primary
                } else {
                    focused
                };
                return self.activate(control);
            }
            0x20 if !event.repeated && self.edit().is_none() => return self.activate(focused),
            99 if event.mods.ctrl() && self.share().is_some() => return self.activate(Content),
            _ => {
                if let Some(field) = self.edit() {
                    text_field::key(field, event);
                }
            }
        }
        None
    }

    pub(super) fn pointer(
        &mut self,
        text: &mut Text,
        bounds: Rect,
        event: PointerEvent,
    ) -> (PointerHit<Control>, bool, Option<Control>) {
        let hit = event
            .position()
            .and_then(|(x, y)| {
                self.layout(text, bounds)
                    .hit(self, text, (x as i32, y as i32))
            })
            .map_or(PointerHit::None, |control| {
                if control == Content && self.creating() {
                    PointerHit::Text
                } else {
                    PointerHit::Action(control)
                }
            });
        let now = monotonic_ns();
        let (changed, activated) = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                ..
            } => {
                if pressed {
                    let control = if matches!(hit, PointerHit::Text) {
                        Some(Content)
                    } else {
                        hit.action()
                    };
                    self.focus.pointer(control.map(|c| c as usize), now);
                }
                let (_, activated) = self.pointer.button(hit, pressed, now);
                (true, activated)
            }
            _ => (self.pointer.track(hit.action(), now), None),
        };
        let edited = self
            .edit()
            .is_some_and(|field| text_field::pointer(field, text, event));
        (hit, changed || edited, activated)
    }
}

impl App {
    pub(in crate::app::network) fn sharing_key(&mut self, event: KeyEvent) {
        let Some(dialog) = &mut self.network.sharing else {
            return;
        };
        let effect = dialog.key(event);
        self.sharing_effect(effect);
    }

    pub(in crate::app::network) fn sharing_pointer(&mut self, event: PointerEvent) {
        let Some(dialog) = &mut self.network.sharing else {
            return;
        };
        let (hit, changed, activated) = dialog.pointer(&mut self.text, self.layout.full, event);
        if event.position().is_some() {
            self.seat.set_pointer_cursor(
                self.window.cursor_shapes.as_ref(),
                &self.window.shell.queue,
                stilra_app::pointer::shape(hit),
            );
        }
        if changed || activated.is_some() {
            let effect = activated.and_then(|control| dialog.activate(control));
            self.sharing_effect(effect);
        }
    }

    fn sharing_effect(&mut self, effect: Option<Effect>) {
        match effect {
            Some(Effect::Close) => self.close_network(),
            Some(Effect::Submit(action)) => self.request_sharing(action),
            Some(Effect::Copy(address)) => {
                let copied = self.copy_clipboard_text(&address);
                if let Some(dialog) = &mut self.network.sharing {
                    dialog.copied = copied.into();
                    dialog.copied_until = Some(monotonic_ns() + 1_500_000_000);
                }
            }
            None => {}
        }
        self.invalidate();
    }
}
