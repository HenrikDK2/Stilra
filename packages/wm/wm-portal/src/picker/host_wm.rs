//! `Picker` implementation over `Host`, and wm-initiated entry points.
use super::{
    BindOutcome, BindRequest, ConsentRequest, PickKind, PickOutcome, PickRequest, Picker,
    consent::Consent,
    host::{DIRECT_TICKET, Host},
    surface::{Kind, Surface},
};

use crate::{
    protocol::share::{wm_share_consent_v1::WmShareConsentV1, wm_share_v1::SourceKind},
    wm::WmLink,
};

use std::{
    os::fd::BorrowedFd,
    time::{Duration, Instant},
};

use stilra_image::Image;

pub struct Real(pub Host);

impl Picker for Real {
    fn open(&mut self, request: PickRequest) {
        self.0.open(request);
    }

    fn close(&mut self, ticket: u64) {
        self.0.close(ticket);
    }

    fn take_outcomes(&mut self, outcomes: &mut Vec<(u64, PickOutcome)>) {
        self.0.take_outcomes(outcomes);
    }

    fn take_views(&mut self, views: &mut Vec<(u64, String)>) {
        views.append(&mut self.0.views);
    }

    fn show_frame(&mut self, ticket: u64, frame: Image) {
        self.0.show_frame(ticket, frame);
    }

    fn attach(&mut self, link: &WmLink) {
        self.0.attach(link);
    }

    fn timer(&self) -> Option<BorrowedFd<'_>> {
        self.0.timer_fd()
    }

    fn dispatch(&mut self) {
        self.0.dispatch();
    }

    fn consent(&mut self, request: ConsentRequest) {
        self.0.consent(request);
    }

    fn direct(&mut self, kind: PickKind) {
        self.0.direct(kind);
    }

    fn consent_cancelled(&mut self, object: &WmShareConsentV1) {
        self.0.consent_cancelled(object);
    }

    fn bind(&mut self, request: BindRequest) {
        self.0.bind(request);
    }

    fn close_bind(&mut self, ticket: u64) {
        self.0.close_bind(ticket);
    }

    fn take_binds(&mut self, answers: &mut Vec<(u64, BindOutcome)>) {
        answers.append(&mut self.0.bind_answers);
    }
}

/// `WM_TEST_TIME_SCALE`: positive integer divisor of product timeouts.
pub(super) fn time_scale() -> u32 {
    stilra_os::time::scale()
}

impl Host {
    /// Picker opened by wm itself: switch or screenshot.
    pub fn direct(&mut self, kind: PickKind) {
        self.open(PickRequest {
            ticket: DIRECT_TICKET,
            kind,
            app_id: String::new(),
            types: crate::grants::source::SOURCE_MONITOR | crate::grants::source::SOURCE_WINDOW,
            remember: false,
        });
    }

    /// Shows the dialog once the overlay globals are bound; asks for them first.
    pub fn consent(&mut self, request: ConsentRequest) {
        self.subscribe();
        self.waiting_consent.push_back(request);
        self.advance();
    }

    /// Dialogs that waited for the globals, one at a time.
    pub(super) fn show_waiting_consent(&mut self) {
        let ready = self.link.as_ref().is_some_and(|link| link.state.ready());

        if !ready || self.consent.is_some() {
            return;
        }

        if let Some(request) = self.waiting_consent.pop_front() {
            self.show_consent(request);
        }
    }

    fn show_consent(&mut self, request: ConsentRequest) {
        let Some(link) = &mut self.link else {
            request
                .object
                .answer(crate::protocol::share::wm_share_consent_v1::Answer::Deny);
            return;
        };

        if self.consent.is_some() {
            request
                .object
                .answer(crate::protocol::share::wm_share_consent_v1::Answer::Deny);
            return;
        }

        let globals = &link.state.globals;
        let (Some(compositor), Some(shell)) = (&globals.compositor, &globals.shell) else {
            request
                .object
                .answer(crate::protocol::share::wm_share_consent_v1::Answer::Deny);
            return;
        };

        let kind = if request.source_kind == SourceKind::Toplevel as u32 {
            "Window"
        } else {
            "Screen"
        };
        let queue = link.queue.handle();
        let surface = Surface::new(
            Kind::Consent,
            compositor,
            shell,
            None,
            &link.state.globals.scaling,
            &queue,
        );

        self.consent = Some(super::host::ActiveConsent {
            consent: Consent::new(request.exe, request.app_id, kind, request.label),
            object: request.object,
            surface,
        });
        self.arm_at =
            Some(Instant::now() + Duration::from_millis(super::consent::ARM_MS) / time_scale());
        let _ = link.connection.flush();
        self.schedule();
    }

    pub fn consent_cancelled(&mut self, object: &WmShareConsentV1) {
        use wayland_client::Proxy;

        if self.consent_id().is_some_and(|id| id == object.id()) {
            self.consent = None;
            self.arm_at = None;
        }
    }
}
