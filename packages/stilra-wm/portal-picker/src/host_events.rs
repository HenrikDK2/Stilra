//! Event processing of the host: input to model, feed changes, outcomes.
use super::{
    PickOutcome,
    bind::BindOutcome,
    consent::Decision,
    data::Catalog,
    host::{ActiveConsent, Host},
    keys::{self, Reply},
    layout::Layout,
    model::Model,
    pointer,
    session::Event,
    surface::Kind,
    ui::input::{Key, Navigation, Pointer},
};

use stilra_share_protocol::client::wm_share_consent_v1::Answer;

impl Host {
    /// The wm connection or the timer woke the portal.
    pub fn dispatch(&mut self) {
        if let Some(timer) = &mut self.timer
            && timer.consume().is_ok()
        {
            self.timer_at = None;
        }

        let Some(link) = &mut self.link else {
            return;
        };

        if link.queue.dispatch_pending(&mut link.state).is_err() {
            return;
        }

        self.watch_clipboard();
        self.advance();
        self.process();
        self.arm_consent();
        self.tick_thumbs();
        self.schedule();
    }

    fn process(&mut self) {
        let Some(link) = &mut self.link else {
            return;
        };

        let events = std::mem::take(&mut link.state.events);
        let catalog_changed = std::mem::take(&mut link.state.feed.changed);
        let mut redraw = catalog_changed || link.state.thumbs.dirty;

        if catalog_changed
            && let Some(active) = &mut self.active
            && active.pointer.feedback.take_press().is_some()
        {
            active.pointer.cancel();
        }

        link.state.thumbs.dirty = false;

        redraw |= self.preselect();

        for event in events {
            let pointer = match &event {
                Event::ColorPosition(x, y, _) => {
                    Some((Kind::Color, Pointer::Move(*x as i32, *y as i32)))
                }
                Event::Pointer(kind, pointer) => Some((*kind, *pointer)),
                _ => None,
            };

            redraw |= self.handle(event);

            if let Some((kind, pointer)) = pointer {
                self.update_pointer_cursor(kind, pointer);
            }
        }

        redraw |= self.field_frame();
        redraw |= self.scroll_frame();

        if redraw {
            self.sync_thumbs();
        }

        self.paint_all(redraw);
    }

    /// True when something needs painting.
    fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Configure(kind, size) => {
                self.configure(kind, size);
                true
            }
            Event::Closed(Kind::Consent) => {
                self.answer(Answer::Deny);
                false
            }
            Event::Closed(Kind::Bind) => {
                self.bind_decide(Some(BindOutcome::Deny));
                false
            }
            Event::Closed(Kind::Access) => {
                self.access_decide(super::AccessOutcome::Unavailable);
                false
            }
            Event::Closed(_) => {
                self.finish(PickOutcome::Cancelled);
                false
            }
            Event::Entered(kind) => kind == Kind::Color,
            Event::Scale => true,
            Event::BufferScale(kind, proxy, factor) => self.buffer_scale(kind, &proxy, factor),
            Event::Key(Kind::Color, key) => {
                let reply = self
                    .active
                    .as_mut()
                    .and_then(|active| active.color.as_mut())
                    .map(|color| color.key(&key));

                self.color_reply(reply)
            }
            Event::ColorPosition(x, y, pick) => {
                let reply = self
                    .active
                    .as_mut()
                    .and_then(|active| active.color.as_mut())
                    .map(|color| color.position(x, y, pick));
                self.color_reply(reply)
            }
            Event::Pointer(Kind::Color, input) => {
                let reply = self
                    .active
                    .as_mut()
                    .and_then(|active| active.color.as_mut())
                    .map(|color| color.pointer(input));

                self.color_reply(reply)
            }
            Event::Key(kind @ (Kind::Picker | Kind::Bind), key)
                if self.field_clipboard_key(kind, key) =>
            {
                true
            }

            Event::Key(Kind::Bind, key) => self.bind_input(|bind| bind.ui.key(&key)),
            Event::Key(Kind::Access, key) => self.access_input(|dialog| dialog.key(key)),
            Event::BindModifiers(mods) => self.bind_modifiers(mods),
            Event::Button(Kind::Bind, code) => self.bind_button(code),
            Event::Button(..) => false,
            Event::Pointer(Kind::Access, pointer) => {
                self.access_input(|dialog| dialog.pointer(pointer))
            }
            Event::Pointer(Kind::Bind, pointer) => self.bind_pointer(pointer),
            Event::Key(Kind::Consent, key) => {
                self.consent_input(|consent| consent.consent.key(&key))
            }
            Event::Pointer(Kind::Consent, pointer) => self.consent_input(|consent| {
                let size = consent.surface.size();
                consent
                    .consent
                    .pointer(size.width as i32, size.height as i32, pointer)
            }),
            Event::Key(Kind::Picker, key) => self.picker_key(key),
            Event::Pointer(Kind::Picker, input) if self.field_pointer(Kind::Picker, input) => true,
            Event::Pointer(Kind::Picker, input) => {
                let reply = self.with_picker(|model, catalog, layout, pointer| {
                    let focus_changed = matches!(input, Pointer::Down(..))
                        && std::mem::replace(&mut model.navigation, Navigation::Pointer)
                            == Navigation::Keyboard;

                    let reply = pointer::pointer(model, catalog, layout, pointer, input);

                    if focus_changed && reply == Reply::None {
                        return Reply::Redraw;
                    }

                    reply
                });

                self.reply(reply)
            }
            Event::Key(Kind::Region, key) => {
                let reply = self
                    .active
                    .as_mut()
                    .and_then(|active| active.region.as_mut())
                    .map(|region| region.key(&key));

                self.region_reply(reply)
            }
            Event::Pointer(Kind::Region, input) => {
                let reply = self
                    .active
                    .as_mut()
                    .and_then(|active| active.region.as_mut())
                    .map(|region| region.pointer(input));

                self.region_reply(reply)
            }
        }
    }

    fn picker_key(&mut self, key: Key) -> bool {
        use super::hit::Hit;

        let reply = self.with_picker(|model, catalog, layout, pointer| {
            let reply = keys::key(model, catalog, layout, &key);

            if reply == Reply::Redraw {
                model.navigation = Navigation::Keyboard;
                pointer.cancel();
                pointer.hover = match pointer.hover {
                    Some(Hit::Grid | Hit::Card(_)) => Some(Hit::Grid),
                    _ => None,
                };
            }

            reply
        });

        self.reply(reply)
    }

    /// Runs `step` over the picker's model, catalog, layout and hover.
    pub(super) fn with_picker(
        &mut self,
        step: impl FnOnce(&mut Model, &Catalog, &Layout, &mut pointer::PickerPointer) -> Reply,
    ) -> Reply {
        let (Some(link), Some(active)) = (&self.link, &mut self.active) else {
            return Reply::None;
        };

        let Some(surface) = &active.surface else {
            return Reply::None;
        };

        let catalog = &link.state.feed.catalog;
        let size = surface.size();
        let layout = Layout::new(
            size.width as i32,
            size.height as i32,
            &active.model,
            catalog,
        );

        step(&mut active.model, catalog, &layout, &mut active.pointer)
    }

    fn reply(&mut self, reply: Reply) -> bool {
        match reply {
            Reply::None => false,
            Reply::Redraw => true,
            Reply::Cancel => {
                self.finish(PickOutcome::Cancelled);
                false
            }
            Reply::Share => {
                let outcome = self.chosen();

                self.finish(outcome);
                false
            }
            Reply::DrawRegion => {
                self.open_region(false);
                false
            }
        }
    }

    fn region_reply(&mut self, reply: Option<Reply>) -> bool {
        match reply {
            Some(Reply::Share) => {
                let outcome = self.region_chosen();

                self.finish(outcome);
                false
            }
            Some(Reply::Cancel) => {
                self.close_region();
                false
            }
            Some(Reply::Redraw) => true,
            _ => false,
        }
    }

    fn consent_input(
        &mut self,
        input: impl FnOnce(&mut ActiveConsent) -> (Reply, Option<Decision>),
    ) -> bool {
        let Some(consent) = &mut self.consent else {
            return false;
        };

        let (reply, decision) = input(consent);
        self.decide(decision);
        reply == Reply::Redraw
    }

    fn decide(&mut self, decision: Option<Decision>) {
        match decision {
            Some(Decision::Deny) => self.answer(Answer::Deny),
            Some(Decision::Allow(0)) => self.answer(Answer::Once),
            Some(Decision::Allow(1)) => self.answer(Answer::Session),
            Some(Decision::Allow(_)) => self.answer(Answer::Always),
            None => {}
        }
    }

    pub(super) fn answer(&mut self, answer: Answer) {
        if let Some(consent) = self.consent.take() {
            consent.object.answer(answer);
            self.arm_at = None;

            if let Some(link) = &self.link {
                let _ = link.connection.flush();
            }
        }
    }
}
