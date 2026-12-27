//! Capture state from `wm_panel_v1`: the LIVE chip count, the Sharing popover
//! and the saved permissions list. Requests go back over the same protocol.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`, panel section.

pub mod popover;
mod rail;

pub use popover::{Action, Popover, Tone};

use std::time::{Duration, Instant};
use stilra_ui::interact::{PointerFeedback, PointerHit};
use stilra_wlclient::monotonic_ns;
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::{CaptureKind, Event, WmPanelV1};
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
    pub pointer: PointerFeedback<usize>,
    pub tip_line: Option<usize>,
    pub focus: Option<usize>,
    popover: Option<Popover>,
    offset: i32,
    viewport: i32,
    /// Session list or grants changed since the main loop last looked.
    pub changed: bool,
    test_tick_on_press: bool,
}

impl Capture {
    pub fn new() -> Self {
        Self {
            test_tick_on_press: stilra_sys::test_var!("WM_TEST_PANEL_CLOCK_ON_PRESS").is_some(),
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
                started: {
                    let now = Instant::now();
                    now.checked_sub(Duration::from_millis(age_ms.into()))
                        .unwrap_or(now)
                },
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
        self.popover.get_or_insert_with(|| {
            let mut page = match self.page {
                Page::Sessions => {
                    Popover::sessions(&self.sessions, self.grants.len(), Instant::now())
                }
                Page::Saved => Popover::saved(&self.grants),
            };

            self.offset = self.offset.min((page.height - self.viewport).max(0));
            page.shift(-self.offset);
            page
        })
    }

    pub(crate) fn fit(&mut self, height: i32) -> i32 {
        if self.viewport != height {
            self.viewport = height.max(0);
            self.popover = None;
            self.reveal();
        }
        self.popover().height
    }

    fn move_by(&mut self, delta: i32) {
        let limit = (self.popover().height - self.viewport).max(0);
        let next = self.offset.saturating_add(delta).clamp(0, limit);
        let dy = self.offset - next;
        if dy != 0 {
            self.offset = next;
            self.pointer = Default::default();
            self.tip_line = None;
            self.popover
                .as_mut()
                .expect("layout computed above")
                .shift(dy);
            self.changed = true;
        }
    }

    pub(crate) fn scroll(&mut self, vertical: f64) {
        self.focus = None;
        self.move_by((vertical * 4.).round() as i32);
    }

    fn reveal(&mut self) {
        if let Some(index) = self.focus
            && let Some(button) = self.popover().buttons.get(index)
        {
            let rect = button.rect;
            let delta = if index == 0 {
                -self.offset
            } else if rect.y < 8 {
                rect.y - 8
            } else {
                (rect.bottom() + 8 - self.viewport).max(0)
            };

            self.move_by(delta);
        }
    }

    /// Drops the cached layout and pointer state when the buttons can change.
    pub fn invalidate(&mut self) {
        self.pointer = PointerFeedback::default();
        self.tip_line = None;
        self.focus = None;
        self.refresh_popover();
    }

    pub fn reset_page(&mut self) {
        self.offset = 0;
        self.page = Page::Sessions;
        self.invalidate();
    }

    pub fn key(&mut self, event: stilra_wlclient::KeyEvent) -> bool {
        use stilra_input::keys::{
            KEY_DOWN, KEY_ENTER, KEY_KEYPAD_ENTER, KEY_SPACE, KEY_TAB, KEY_UP,
        };
        let count = self.popover().buttons.len();

        if count == 0 {
            return false;
        }

        match event.key {
            KEY_UP | KEY_DOWN | KEY_TAB => {
                let back = event.key == KEY_UP || event.key == KEY_TAB && event.mods.shift();
                self.focus = Some(match (self.focus, back) {
                    (None, false) => 0,
                    (None, true) => count - 1,
                    (Some(index), false) => (index + 1) % count,
                    (Some(index), true) => (index + count - 1) % count,
                });
            }
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if let Some(index) = self.focus => {
                let action = self.popover().buttons[index].action.clone();
                self.act(&action);
                self.focus = match action {
                    Action::OpenSaved => Some(0),
                    Action::Back => self.popover().buttons.len().checked_sub(1),
                    _ => None,
                };
            }
            _ => return false,
        }

        self.tip_line = None;
        self.reveal();
        true
    }

    fn refresh_popover(&mut self) {
        self.popover = None;
        self.changed = true;
    }

    /// Pointer at body-space `at` (`None`: left the popup). True when the popover must repaint.
    pub fn point(&mut self, at: Option<(i32, i32)>) -> bool {
        let target = at.and_then(|(x, y)| self.hit(x, y).action());
        let line = at.and_then(|(x, y)| {
            self.popover()
                .lines
                .iter()
                .position(|line| line.rect.contains(x, y))
        });
        let tip_changed = self.tip_line != line;
        self.tip_line = line;
        let focus_changed = self.focus.take().is_some();

        self.pointer.track(target, monotonic_ns()) || tip_changed || focus_changed
    }

    fn hit(&mut self, x: i32, y: i32) -> PointerHit<usize> {
        self.popover()
            .hit(x, y)
            .map_or(PointerHit::None, PointerHit::Action)
    }

    pub fn pointer_over_action(&self) -> bool {
        self.pointer.hovered().is_some()
    }

    /// The minute refresh must preserve an in-flight button press.
    pub fn button(&mut self, pressed: bool, x: i32, y: i32) -> bool {
        let hit = self.hit(x, y);
        let (repaint, action) = self.pointer.button(hit, pressed, monotonic_ns());

        if pressed && hit.action().is_some() && std::mem::take(&mut self.test_tick_on_press) {
            self.tick();
        }

        if let Some(index) = action {
            let action = self.popover().buttons[index].action.clone();
            self.act(&action);
        }

        repaint
    }

    /// Runs a popover button: protocol requests, or page changes.
    fn act(&mut self, action: &Action) {
        if matches!(action, Action::OpenSaved | Action::Back) {
            self.offset = 0;
        }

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

#[cfg(test)]
mod tests;
