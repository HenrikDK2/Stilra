//! GlobalShortcuts approval dialog on the host: one overlay at a time, the
//! next request waits for the globals or for the dialog before it.
use super::{
    bind::{BindOutcome, BindRequest},
    bind_ui::BindUi,
    host::{ActiveBind, Host},
    keys::Reply,
    surface::Kind,
};

impl Host {
    pub(super) fn bind_input(
        &mut self,
        input: impl FnOnce(&mut ActiveBind) -> (Reply, Option<BindOutcome>),
    ) -> bool {
        let Some(bind) = &mut self.bind else {
            return false;
        };

        let (reply, outcome) = input(bind);

        self.bind_decide(outcome);
        reply == Reply::Redraw
    }

    /// Shows the dialog once the overlay globals are bound; asks for them first.
    pub fn bind(&mut self, request: BindRequest) {
        if self.link.is_none() {
            self.bind_answers.push((request.ticket, BindOutcome::Deny));
            return;
        }

        self.subscribe();
        self.waiting_binds.push_back(request);
        self.advance();
    }

    /// Abandons the dialog of `ticket`, open or waiting.
    pub fn close_bind(&mut self, ticket: u64) {
        self.waiting_binds
            .retain(|request| request.ticket != ticket);

        if self.bind.as_ref().is_some_and(|bind| bind.ticket == ticket) {
            self.bind = None;
        }
    }

    /// Opens the next waiting dialog when the globals are bound and none is up.
    pub(super) fn show_waiting_bind(&mut self) {
        let ready = self.link.as_ref().is_some_and(|link| link.state.ready());

        if !ready || self.bind.is_some() {
            return;
        }

        let Some(request) = self.waiting_binds.pop_front() else {
            return;
        };

        let Some(link) = &mut self.link else {
            return;
        };

        let Some(surface) = link.overlay(Kind::Bind, None, None) else {
            self.bind_answers.push((request.ticket, BindOutcome::Deny));
            return;
        };

        self.bind = Some(ActiveBind {
            ticket: request.ticket,
            ui: BindUi::new(request.app_id, request.items, request.manage),
            motion: stilra_app::pointer::Motion::new(),
            surface,
            frost: stilra_app::FrostRegion::default(),
        });

        let _ = link.connection.flush();
    }

    /// The user answered: the dialog closes and the portal hears it.
    pub(super) fn bind_decide(&mut self, outcome: Option<BindOutcome>) {
        let Some(outcome) = outcome else {
            return;
        };

        if let Some(bind) = self.bind.take() {
            self.bind_answers.push((bind.ticket, outcome));
        }

        self.advance();
    }
}
