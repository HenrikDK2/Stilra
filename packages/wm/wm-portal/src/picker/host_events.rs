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
use stilra_wlclient::{Scale, Size};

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

        redraw |= self.preselect();

        for event in events {
            redraw |= self.handle(event);
        }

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
            Event::BufferScale(kind, proxy, factor) => self
                .surface_mut(kind)
                .filter(|surface| surface.surface() == &proxy)
                .is_some_and(|surface| {
                    let before = surface.scale();
                    surface.set_fallback(Scale::from_integer(factor.max(1)));
                    surface.scale() != before
                }),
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
            Event::Key(Kind::Bind, key) => self.bind_input(|bind| bind.ui.key(&key)),
            Event::Key(Kind::Access, key) => self.access_input(|dialog| dialog.key(key)),
            Event::Pointer(Kind::Access, pointer) => {
                self.access_input(|dialog| dialog.pointer(pointer))
            }
            Event::Pointer(Kind::Bind, pointer) => self.bind_input(|bind| {
                let size = bind.surface.size();

                bind.ui
                    .pointer(size.width as i32, size.height as i32, pointer)
            }),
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

                let size = consent.surface.size();
                let (reply, decision) =
                    consent
                        .consent
                        .pointer(size.width as i32, size.height as i32, pointer);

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

    fn surface_mut(&mut self, kind: Kind) -> Option<&mut Surface> {
        match kind {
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
            Kind::Access => self.access.as_mut().map(|dialog| &mut dialog.surface),
        }
    }

    fn configure(&mut self, kind: Kind, size: Size) {
        let Some(surface) = self.surface_mut(kind) else {
            return;
        };

        surface.configure(size);

        let (width, height) = (size.width as i32, size.height as i32);

        match kind {
            Kind::Picker => {
                self.preselect();
            }
            Kind::Consent | Kind::Access => {}
            Kind::Bind => {
                if let Some(bind) = &mut self.bind {
                    bind.ui.resize(height);
                }
            }
            Kind::Color => {
                if let Some(active) = &mut self.active {
                    active
                        .color
                        .get_or_insert_with(|| ColorUi::new(width, height));
                }
            }
            Kind::Region => {
                let (Some(active), Some(link)) = (&mut self.active, &self.link) else {
                    return;
                };

                active.region.get_or_insert_with(|| {
                    let name = active
                        .region_output
                        .as_deref()
                        .or_else(|| link.state.output_of(Kind::Picker))
                        .unwrap_or_default();
                    let last = link
                        .state
                        .feed
                        .catalog
                        .last_region
                        .as_ref()
                        .filter(|last| last.output == name)
                        .map(|last| {
                            stilra_ui::Rect::new(
                                last.x,
                                last.y,
                                last.width as i32,
                                last.height as i32,
                            )
                        });

                    RegionUi::new(name.to_owned(), width, height, !active.region_only, last)
                });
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
        let size = surface.size();
        let layout = Layout::new(
            size.width as i32,
            size.height as i32,
            &active.model,
            catalog,
        );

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
