//! Capture state from `wm_panel_v1`: the LIVE chip count, the Sharing popover
//! and the saved permissions list. Requests go back over the same protocol.
//!
//! Behavior: `docs/behavior.md` `## Screen sharing`, panel section.

#[path = "live/popover.rs"]
pub mod popover;
#[path = "live/rail.rs"]
mod rail;

pub use popover::{Action, Popover, Tone};

use std::time::{Duration, Instant};
use stilra_panel_protocol::panel::wm_panel_v1::{CaptureKind, Event, WmPanelV1};
use stilra_ui::interact::Interact;
use wayland_client::{Proxy, WEnum};

/// First protocol version with capture events and requests.
const CAPTURE_VERSION: u32 = 2;

pub struct Viewer {
    pub id: u32,
    pub name: String,
}

pub struct Session {
    pub id: u32,
    pub direct: bool,
    pub app: String,
    pub source: String,
    pub paused: bool,
    pub size: (u32, u32),
    pub started: Instant,
    pub viewers: Vec<Viewer>,
}

pub struct Grant {
    pub id: String,
    pub app_key: String,
    pub label: String,
    pub mode: u32,
}

/// Which page of the popover is showing.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Sessions,
    Saved,
}

#[derive(Default)]
pub struct Capture {
    pub sessions: Vec<Session>,
    pending: Vec<Session>,
    grants: Vec<Grant>,
    page: Page,
    panel: Option<WmPanelV1>,
    /// Pointer hover and press over the buttons of the cached popover.
    pub pointer: Interact,
    popover: Option<Popover>,
    /// Session list or grants changed since the main loop last looked.
    pub changed: bool,
    test_tick_on_press: bool,
}

impl Capture {
    pub fn new() -> Self {
        Self {
            test_tick_on_press: std::env::var_os("WM_TEST_PANEL_CLOCK_ON_PRESS").is_some(),
            ..Self::default()
        }
    }

    /// Applies a capture event; other events are ignored.
    pub fn handle(&mut self, panel: &WmPanelV1, event: Event) {
        match event {
            Event::CaptureReset => self.pending.clear(),
            Event::CaptureSession {
                session,
                kind,
                app,
                source,
                paused,
                width,
                height,
                age_ms,
            } => self.pending.push(Session {
                id: session,
                direct: kind == WEnum::Value(CaptureKind::Direct),
                app,
                source,
                paused: paused != 0,
                size: (width, height),
                started: Instant::now() - Duration::from_millis(age_ms.into()),
                viewers: Vec::new(),
            }),
            Event::CaptureViewer { viewer, name } => {
                if let Some(session) = self.pending.last_mut() {
                    session.viewers.push(Viewer { id: viewer, name });
                }
            }
            Event::CaptureDone => {
                std::mem::swap(&mut self.sessions, &mut self.pending);
                self.invalidate();
            }
            Event::Grant {
                id,
                app_key,
                source_label,
                persist_mode,
            } => {
                self.grants.retain(|grant| grant.id != id);
                self.grants.push(Grant {
                    id,
                    app_key,
                    label: source_label,
                    mode: persist_mode,
                });
                self.invalidate();
            }
            Event::GrantRemoved { id } => {
                self.grants.retain(|grant| grant.id != id);
                self.invalidate();
            }
            _ => return,
        }

        if self.panel.is_none() {
            self.panel = Some(panel.clone());
        }
    }

    /// Chip badge: the number of live sessions.
    pub fn count(&self) -> u16 {
        self.sessions.len() as u16
    }

    /// The layout of the open page; rebuilt only after a change.
    pub fn popover(&mut self) -> &Popover {
        if self.popover.is_none() {
            let now = Instant::now();

            self.popover = Some(match self.page {
                Page::Sessions => Popover::sessions(&self.sessions, self.grants.len(), now),
                Page::Saved => Popover::saved(&self.grants),
            });
        }

        self.popover.as_ref().unwrap()
    }

    /// Drops the cached layout and pointer state when the buttons can change.
    pub fn invalidate(&mut self) {
        self.pointer = Interact::default();
        self.refresh_popover();
    }

    fn refresh_popover(&mut self) {
        self.popover = None;
        self.changed = true;
    }

    /// Pointer at body-space `at` (`None`: left the popup). True when the popover must repaint.
    pub fn point(&mut self, at: Option<(i32, i32)>) -> bool {
        let hit = at.and_then(|(x, y)| self.popover().hit(x, y));
        let cancelled = at.is_none() && self.pointer.pressed().is_some();

        let changed = self.pointer.hover(hit).is_some();

        if cancelled {
            self.pointer.release();
        }

        changed || cancelled
    }

    pub fn pointer_over_action(&self) -> bool {
        self.pointer.hovered().is_some()
    }

    /// Left button down over a popover button. True when the popover must repaint.
    pub fn press(&mut self) -> bool {
        let pressed = self.pointer.press().is_some();

        // The journey delivers the minute refresh between the two button edges.
        if pressed && std::mem::take(&mut self.test_tick_on_press) {
            self.tick();
        }

        pressed
    }

    /// Left button up: the button pressed and still hovered runs.
    /// True when the popover must repaint.
    pub fn release(&mut self) -> bool {
        let pressed = self.pointer.pressed().is_some();

        if let Some(index) = self.pointer.release() {
            let action = self.popover().buttons[index].action.clone();
            self.act(&action);
        }

        pressed
    }

    /// Runs a popover button: protocol requests, or page changes.
    fn act(&mut self, action: &Action) {
        match action {
            Action::OpenSaved => self.page = Page::Saved,
            Action::Back => self.page = Page::Sessions,
            Action::StopAll => self.request(|panel| panel.stop_all_captures()),
            Action::Stop(session) => self.request(|panel| panel.stop_capture(*session)),
            Action::StopViewer { session, viewer } => {
                self.request(|panel| panel.stop_viewer(*session, *viewer));
            }
            Action::Revoke(id) => self.request(|panel| panel.revoke_grant(id.clone())),
        }

        self.invalidate();
    }

    fn request(&self, send: impl FnOnce(&WmPanelV1)) {
        if let Some(panel) = self
            .panel
            .as_ref()
            .filter(|p| p.version() >= CAPTURE_VERSION)
        {
            send(panel);
        }
    }

    /// The minute tick: elapsed times in the popover move on.
    pub fn tick(&mut self) {
        if !self.sessions.is_empty() {
            self.refresh_popover();
        }
    }
}
