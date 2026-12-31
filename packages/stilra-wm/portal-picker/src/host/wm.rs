//! `Picker` implementation over `Host`, and wm-initiated entry points.
use crate::{
    BindOutcome, BindRequest, ConsentRequest, PickOutcome, PickRequest, Picker, consent::Consent,
    host::Host, surface::Kind,
};

use stilra_share_protocol::client::{
    wm_share_consent_v1::WmShareConsentV1,
    wm_share_v1::{SourceKind, WmShareV1},
};

use stilra_wlclient::wayland_client::Connection;

use std::{os::fd::BorrowedFd, time::Duration};

use stilra_image_api::Image;

pub struct Real(pub Host);

impl Picker for Real {
    fn set_look(&mut self, look: &stilra_config::Look) {
        if self.0.look.font != look.font || self.0.look.mono != look.mono {
            self.0.text = None;
        }
        self.0.look = look.clone();
        self.0.paint_all(true);
    }

    fn open_access(&mut self, request: crate::AccessRequest) -> bool {
        self.0.open_access(request)
    }

    fn close_access(&mut self, handle: &str) {
        self.0.close_access(handle);
    }

    fn take_access(&mut self) -> Vec<(String, crate::AccessOutcome)> {
        std::mem::take(&mut self.0.access_answers)
    }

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

    fn attach(&mut self, connection: &Connection, share: Option<&WmShareV1>) {
        self.0.attach(connection, share);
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
    stilra_os_api::time::scale()
}

impl Host {
    /// Shows the dialog once the overlay globals are bound; asks for them first.
    pub fn consent(&mut self, request: ConsentRequest) {
        self.subscribe();
        self.waiting_consent.push_back(request);
        self.advance();
    }

    /// Dialogs that waited for the globals, one at a time.
    pub(super) fn show_waiting_consent(&mut self) {
        while self.consent.is_none() && self.link.as_ref().is_some_and(|link| link.state.ready()) {
            let Some(request) = self.waiting_consent.pop_front() else {
                break;
            };

            self.show_consent(request);
        }
    }

    fn show_consent(&mut self, request: ConsentRequest) {
        let Some(link) = &mut self.link else {
            request
                .object
                .answer(stilra_share_protocol::client::wm_share_consent_v1::Answer::Deny);
            return;
        };

        if self.consent.is_some() {
            request
                .object
                .answer(stilra_share_protocol::client::wm_share_consent_v1::Answer::Deny);
            return;
        }

        let Some(surface) = link.overlay(Kind::Consent, None, None) else {
            request
                .object
                .answer(stilra_share_protocol::client::wm_share_consent_v1::Answer::Deny);
            crate::surface::flush(&link.connection);
            return;
        };

        let kind = if request.source_kind == SourceKind::Toplevel as u32 {
            "Window"
        } else {
            "Screen"
        };

        self.consent = Some(crate::host::ActiveConsent {
            consent: Consent::new(request.exe, request.app_id, kind, request.label),
            motion: stilra_app::pointer::Motion::new(),
            object: request.object,
            surface,
            frost: stilra_app::FrostRegion::default(),
        });
        self.arm_at = Some(
            stilra_sys::time::instant()
                + Duration::from_millis(crate::consent::ARM_MS) / time_scale(),
        );
        crate::surface::flush(&link.connection);
        self.schedule();
    }

    pub fn consent_cancelled(&mut self, object: &WmShareConsentV1) {
        use wayland_client::Proxy;

        let cancelled = object.id();
        self.waiting_consent
            .retain(|request| request.object.id() != cancelled);

        if self.consent_id().is_some_and(|id| id == cancelled) {
            self.consent = None;
            self.arm_at = None;
            self.advance();
            self.schedule();
        }
    }
}
