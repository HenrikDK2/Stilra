//! The real picker: owns the overlay surfaces, drives the model from input
//! and the data feed, and reports outcomes to the portal.

mod bind;
mod color;
mod configure;
mod cursor;
mod events;
mod field;
mod outcome;
mod paint;
mod region;
mod timers;
pub(crate) mod wm;

use super::{
    PickKind, PickOutcome, PickRequest,
    color_ui::ColorUi,
    consent::Consent,
    model::{Context, Model, Purpose},
    region_ui::RegionUi,
    session::State,
    surface::{Kind, Surface, flush},
};

use crate::source::Source;
use std::{
    collections::VecDeque,
    os::fd::{AsFd, BorrowedFd},
    time::{Duration, Instant},
};

use stilra_share_protocol::client::wm_share_v1::WmShareV1;

use wayland_client::{
    Connection, EventQueue, Proxy, backend::ObjectId, protocol::wl_registry::WlRegistry,
};

use stilra_app::PixelCanvas;
use stilra_config::Look;
use stilra_sys::event::{Poll, Timer};
use stilra_ui::{Shapes, Text};

/// A picker or region overlay on screen.
pub(super) struct Active {
    pub ticket: u64,
    pub model: Model,
    pub preselect: Option<Source>,
    pub initialized: bool,
    pub surface: Option<Surface>,
    pub region: Option<RegionUi>,
    pub region_motion: stilra_app::pointer::Motion,
    pub region_surface: Option<Surface>,
    /// Output the region overlay covers, until its first configure builds the tool.
    pub region_output: Option<String>,
    pub pointer: super::pointer::PickerPointer,
    pub motion: stilra_app::pointer::Motion,
    /// Region launched without the picker: Esc ends the request.
    pub region_only: bool,
    /// Color pick overlay (`PickKind::Color`); the model and picker surface
    /// stay unused then.
    pub color: Option<ColorUi>,
    pub color_surface: Option<Surface>,
    /// The portal knows which output the color overlay covers.
    pub color_reported: bool,
}

pub(super) struct ActiveConsent {
    pub consent: Consent,
    pub motion: stilra_app::pointer::Motion,
    pub object: stilra_share_protocol::client::wm_share_consent_v1::WmShareConsentV1,
    pub surface: Surface,
    pub frost: stilra_app::FrostRegion,
}

pub(super) struct ActiveBind {
    pub ticket: u64,
    pub ui: crate::bind::ui::BindUi,
    pub motion: stilra_app::pointer::Motion,
    pub surface: Surface,
    pub frost: stilra_app::FrostRegion,
}

pub(super) struct Link {
    pub connection: Connection,
    pub queue: EventQueue<State>,
    pub state: State,
    pub share: WmShareV1,
}

pub struct Host {
    pub(super) link: Option<Link>,
    pub(super) timer: Option<Timer>,
    pub(super) field_wake: Option<Poll>,
    pub(super) clipboard_watched: bool,
    pub(super) field_focus: Option<Kind>,
    pub(super) field_due: Option<Instant>,
    /// Next frame of a running grid scroll; `None` while the grid is at rest.
    pub(super) scroll_due: Option<Instant>,
    pub(super) active: Option<Active>,
    pub(super) consent: Option<ActiveConsent>,
    pub(super) access: Option<super::access::AccessDialog>,
    pub(super) waiting_access: VecDeque<super::AccessRequest>,
    pub(super) access_answers: Vec<(String, super::AccessOutcome)>,
    pub(super) waiting: VecDeque<PickRequest>,
    pub(super) waiting_consent: VecDeque<super::ConsentRequest>,
    /// GlobalShortcuts approval dialog on screen and those waiting for it.
    pub(super) bind: Option<ActiveBind>,
    pub(super) waiting_binds: VecDeque<super::BindRequest>,
    /// Answers the portal has not taken yet.
    pub(crate) bind_answers: Vec<(u64, super::BindOutcome)>,
    pub(super) outcomes: Vec<(u64, PickOutcome)>,
    /// Color overlays that are up: ticket and output, for the portal to take.
    pub(super) views: Vec<(u64, String)>,
    pub(super) look: Look,
    pub(super) text: Option<Text>,
    pub(super) shapes: Shapes,
    pub(super) canvas: PixelCanvas,
    pub(super) registry: Option<WlRegistry>,
    /// Next thumbnail arming and consent arming deadlines.
    pub(super) next_tick: Option<Instant>,
    pub(super) arm_at: Option<Instant>,
    pub(super) timer_at: Option<Instant>,
}

impl Host {
    pub fn new() -> Self {
        let timer = Timer::new()
            .inspect_err(|error| {
                stilra_log::warn!("portal-picker", error = error, "no picker timer");
            })
            .ok();
        let field_wake = Poll::new()
            .and_then(|poll| match &timer {
                Some(timer) => timer.watch(&poll, 0).map(|()| poll),
                None => Ok(poll),
            })
            .inspect_err(|error| {
                stilra_log::warn!("portal-picker", error = error, "no picker wake poll");
            })
            .ok();

        Self {
            link: None,
            timer,
            field_wake,
            clipboard_watched: false,
            field_focus: None,
            field_due: None,
            scroll_due: None,
            active: None,
            consent: None,
            access: None,
            waiting_access: VecDeque::new(),
            access_answers: Vec::new(),
            waiting: VecDeque::new(),
            waiting_consent: VecDeque::new(),
            bind: None,
            waiting_binds: VecDeque::new(),
            bind_answers: Vec::new(),
            outcomes: Vec::new(),
            views: Vec::new(),
            look: Look::default(),
            text: None,
            shapes: Shapes::default(),
            canvas: PixelCanvas::default(),
            registry: None,
            next_tick: None,
            arm_at: None,
            timer_at: None,
        }
    }

    pub fn attach(&mut self, connection: &Connection, share: Option<&WmShareV1>) {
        let Some(share) = share else {
            return;
        };

        let connection = connection.clone();
        let mut state = State::default();
        self.clipboard_watched = false;

        if self.timer.is_some() {
            let idle = Duration::from_secs(30) / crate::host::wm::time_scale();
            state
                .globals
                .solid
                .retain_released_buffer(8 * 1024 * 1024, idle);
        }

        self.link = Some(Link {
            queue: connection.new_event_queue(),
            connection,
            state,
            share: share.clone(),
        });
    }

    pub fn timer_fd(&self) -> Option<BorrowedFd<'_>> {
        self.field_wake
            .as_ref()
            .map(AsFd::as_fd)
            .or_else(|| self.timer.as_ref().map(AsFd::as_fd))
    }

    pub fn open(&mut self, request: PickRequest) {
        if self.link.is_none() {
            self.outcomes.push((request.ticket, PickOutcome::Failed));
            return;
        }

        self.waiting.push_back(request);
        self.subscribe();
        self.advance();
    }

    pub fn close(&mut self, ticket: u64) {
        self.waiting.retain(|request| request.ticket != ticket);
        self.outcomes.retain(|(finished, _)| *finished != ticket);

        if self
            .active
            .as_ref()
            .is_some_and(|active| active.ticket == ticket)
        {
            self.teardown();
            self.advance();
        }
    }

    /// First use: ask the registry for the globals the overlay needs.
    pub(super) fn subscribe(&mut self) {
        let Some(link) = &mut self.link else {
            return;
        };

        if self.registry.is_none() {
            let queue = link.queue.handle();

            self.registry = Some(link.connection.display().get_registry(&queue, ()));
            flush(&link.connection);
        }
    }

    /// Shows the next waiting request once no overlay is up and globals are bound.
    pub(super) fn advance(&mut self) {
        self.show_waiting_consent();
        self.show_waiting_bind();
        self.show_waiting_access();

        while self.active.is_none() && self.link.as_ref().is_some_and(|link| link.state.ready()) {
            let Some(request) = self.waiting.pop_front() else {
                break;
            };

            self.start(request);
        }
    }

    fn start(&mut self, request: PickRequest) {
        let Some(link) = &mut self.link else {
            self.outcomes.push((request.ticket, PickOutcome::Failed));
            return;
        };

        if !link.state.ready() {
            self.waiting.push_front(request);
            return;
        }

        let color = request.kind == PickKind::Color;
        let kind = if color { Kind::Color } else { Kind::Picker };
        let scrim = (!color).then_some(self.look.theme.overlay_scrim);
        let Some(surface) = link.overlay(kind, None, scrim) else {
            self.outcomes.push((request.ticket, PickOutcome::Failed));
            return;
        };

        // A color pick shows no sources, so it needs no catalog feed.
        if !color && link.state.feed.object.is_none() {
            link.state.feed.object = Some(link.share.get_picker(&link.queue.handle(), ()));
        }

        let purpose = match request.kind {
            PickKind::ScreenCast => Purpose::ScreenCast,
            PickKind::Screenshot | PickKind::Color => Purpose::Screenshot,
        };

        let context = Context {
            purpose,
            app_id: request.app_id,
            types: request.types,
            remember: request.remember,
        };

        let (picker_surface, color_surface) = if color {
            (None, Some(surface))
        } else {
            (Some(surface), None)
        };

        self.active = Some(Active {
            ticket: request.ticket,
            model: Model::new(context),
            preselect: request.preselect,
            initialized: false,
            surface: picker_surface,
            region: None,
            region_motion: stilra_app::pointer::Motion::new(),
            region_surface: None,
            region_output: None,
            pointer: super::pointer::PickerPointer::default(),
            motion: stilra_app::pointer::Motion::new(),
            region_only: false,
            color: None,
            color_surface,
            color_reported: false,
        });
        flush(&link.connection);
    }

    /// Closes every overlay and stops thumbnails; no outcome.
    pub(super) fn teardown(&mut self) {
        self.active = None;

        if let Some(link) = &mut self.link {
            link.state.thumbs.stop_all();

            if let Some(feed) = link.state.feed.object.take() {
                feed.destroy();
            }

            link.state.feed.catalog = Default::default();
            link.state.feed.seen = false;
            link.state.entered.clear();
            flush(&link.connection);
        }

        self.schedule();
    }

    pub(super) fn finish(&mut self, outcome: PickOutcome) {
        if let Some(active) = &self.active {
            self.outcomes.push((active.ticket, outcome));
        }

        self.teardown();
        self.advance();
    }

    pub fn take_outcomes(&mut self, outcomes: &mut Vec<(u64, PickOutcome)>) {
        outcomes.append(&mut self.outcomes);
    }

    pub(super) fn consent_id(&self) -> Option<ObjectId> {
        self.consent.as_ref().map(|consent| consent.object.id())
    }
}
