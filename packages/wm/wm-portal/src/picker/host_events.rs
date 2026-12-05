//! Event processing of the host: input to model, feed changes, outcomes.
use super::{
    PickOutcome,
    bind::BindOutcome,
    color_ui::ColorUi,
    consent::Decision,
    data::Catalog,
    host::Host,
    keys::{self, Reply},
    layout::Layout,
    model::Model,
    pointer,
    region_ui::RegionUi,
    session::Event,
    surface::{Kind, Surface},
};

use crate::protocol::share::wm_share_consent_v1::Answer;

impl Host {
    /// The wm connection or the timer woke the portal.
    pub fn dispatch(&mut self) {
        if let Some(timer) = &mut self.timer {
            let _ = timer.consume();
        }

        let Some(link) = &mut self.link else {
            return;
        };

        if link.queue.dispatch_pending(&mut link.state).is_err() {
            return;
        }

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
        let mut redraw = std::mem::take(&mut link.state.feed.changed) || link.state.thumbs.dirty;

        link.state.thumbs.dirty = false;

        for event in events {
            redraw |= self.handle(event);
        }

        if redraw {
            self.sync_thumbs();
            self.paint_all();
        }
    }

    /// True when something needs painting.
    fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Configure(kind, width, height, serial) => {
                self.configure(kind, width, height, serial);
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
            Event::Closed(_) => {
                self.finish(PickOutcome::Cancelled);
                false
            }
            Event::Entered(kind) => kind == Kind::Color,
            Event::Released(kind) => self.released(kind),
            Event::Scale => true,
            Event::Key(Kind::Color, key) => {
                let reply = self
                    .active
                    .as_mut()
                    .and_then(|active| active.color.as_mut())
                    .map(|color| color.key(&key));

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
            Event::Key(Kind::Bind, key) => {
                let Some(bind) = &mut self.bind else {
                    return false;
                };

                let (reply, outcome) = bind.ui.key(&key);

                self.bind_decide(outcome);
                reply == Reply::Redraw
            }
            Event::Pointer(Kind::Bind, pointer) => {
                let Some(bind) = &mut self.bind else {
                    return false;
                };

                let (width, height) = bind.surface.size;
                let (reply, outcome) = bind.ui.pointer(width, height, pointer);

                self.bind_decide(outcome);
                reply == Reply::Redraw
            }
            Event::Key(Kind::Consent, key) => {
                let Some(consent) = &mut self.consent else {
                    return false;
                };

                let (reply, decision) = consent.consent.key(&key);

                self.decide(decision);
                reply == Reply::Redraw
            }
            Event::Pointer(Kind::Consent, pointer) => {
                let Some(consent) = &mut self.consent else {
                    return false;
                };

                let (width, height) = consent.surface.size;
                let (reply, decision) = consent.consent.pointer(width, height, pointer);

                self.decide(decision);
                reply == Reply::Redraw
            }
            Event::Key(Kind::Picker, key) => {
                let reply = self.with_picker(|model, catalog, layout, _| {
                    keys::key(model, catalog, layout, &key)
                });

                self.reply(reply)
            }
            Event::Pointer(Kind::Picker, input) => {
                let reply = self.with_picker(|model, catalog, layout, hover| {
                    pointer::pointer(model, catalog, layout, hover, input)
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

    fn released(&mut self, kind: Kind) -> bool {
        let surface = match kind {
            Kind::Picker => self
                .active
                .as_mut()
                .and_then(|active| active.surface.as_mut()),
            Kind::Region => self
                .active
                .as_mut()
                .and_then(|active| active.region_surface.as_mut()),
            Kind::Color => self
                .active
                .as_mut()
                .and_then(|active| active.color_surface.as_mut()),
            Kind::Consent => self.consent.as_mut().map(|consent| &mut consent.surface),
            Kind::Bind => self.bind.as_mut().map(|bind| &mut bind.surface),
        };

        surface.is_some_and(Surface::released)
    }

    fn configure(&mut self, kind: Kind, width: i32, height: i32, serial: u32) {
        let output = self
            .link
            .as_ref()
            .and_then(|link| link.state.output_of(Kind::Picker))
            .map(str::to_owned);
        let catalog_last = self
            .link
            .as_ref()
            .and_then(|link| link.state.feed.catalog.last_region.clone());

        match kind {
            Kind::Picker => {
                if let Some(surface) = self
                    .active
                    .as_mut()
                    .and_then(|active| active.surface.as_mut())
                {
                    surface.configure(width, height, serial);
                }
            }
            Kind::Consent => {
                if let Some(consent) = &mut self.consent {
                    consent.surface.configure(width, height, serial);
                }
            }
            Kind::Bind => {
                if let Some(bind) = &mut self.bind {
                    bind.surface.configure(width, height, serial);
                }
            }
            Kind::Color => {
                let Some(active) = &mut self.active else {
                    return;
                };

                if let Some(surface) = &mut active.color_surface {
                    surface.configure(width, height, serial);
                }

                if active.color.is_none() {
                    active.color = Some(ColorUi::new(width, height));
                }
            }
            Kind::Region => {
                let Some(active) = &mut self.active else {
                    return;
                };

                if let Some(surface) = &mut active.region_surface {
                    surface.configure(width, height, serial);
                }

                if active.region.is_none() {
                    let name = active.region_output.clone().or(output).unwrap_or_default();
                    let last = catalog_last.filter(|last| last.output == name).map(|last| {
                        stilra_ui::Rect::new(last.x, last.y, last.width as i32, last.height as i32)
                    });

                    active.region = Some(RegionUi::new(
                        name,
                        width,
                        height,
                        !active.region_only,
                        last,
                    ));
                }
            }
        }
    }

    /// Runs `step` over the picker's model, catalog, layout and hover.
    fn with_picker(
        &mut self,
        step: impl FnOnce(&mut Model, &Catalog, &Layout, &mut Option<super::hit::Hit>) -> Reply,
    ) -> Reply {
        let (Some(link), Some(active)) = (&self.link, &mut self.active) else {
            return Reply::None;
        };

        let Some(surface) = &active.surface else {
            return Reply::None;
        };

        let catalog = &link.state.feed.catalog;
        let layout = Layout::new(surface.size.0, surface.size.1, &active.model, catalog);

        step(&mut active.model, catalog, &layout, &mut active.hover)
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
