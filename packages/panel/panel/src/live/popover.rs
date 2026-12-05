//! Layout of the Sharing popover pages, in body coordinates (origin at the
//! popup's top-left corner past the notch). Painting and hit testing read the
//! same lists.

use super::{Grant, Session};
use stilra_ui::Rect;

use std::time::Instant;

/// Body width of the popover; the 12 px notch comes on top.
pub const WIDTH: i32 = 320;

const PAD: i32 = 12;
const ROW: i32 = 24;
const SAVED_ROW: i32 = 44;

#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    StopAll,
    Stop(u32),
    StopViewer { session: u32, viewer: u32 },
    OpenSaved,
    Back,
    Revoke(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Secondary,
}

pub struct Line {
    pub rect: Rect,
    pub text: String,
    pub tone: Tone,
}

pub struct Button {
    pub rect: Rect,
    pub label: String,
    pub action: Action,
    /// Ends something: tinted with the danger token.
    pub danger: bool,
}

/// One page: texts, buttons and divider rules.
pub struct Popover {
    pub height: i32,
    pub lines: Vec<Line>,
    pub buttons: Vec<Button>,
    pub rules: Vec<Rect>,
}

impl Popover {
    fn new() -> Self {
        Self {
            height: 0,
            lines: Vec::new(),
            buttons: Vec::new(),
            rules: Vec::new(),
        }
    }

    fn line(&mut self, rect: Rect, text: impl Into<String>, tone: Tone) {
        self.lines.push(Line {
            rect,
            text: text.into(),
            tone,
        });
    }

    fn button(&mut self, rect: Rect, label: &str, action: Action, danger: bool) {
        self.buttons.push(Button {
            rect,
            label: label.to_owned(),
            action,
            danger,
        });
    }

    fn rule(&mut self, y: i32) {
        self.rules.push(Rect::new(PAD, y, WIDTH - 2 * PAD, 1));
    }

    /// Header, one block per session with its extra viewers, and the footer.
    pub fn sessions(sessions: &[Session], saved: usize, now: Instant) -> Self {
        let mut page = Self::new();
        let mut y = PAD;
        let apps = if sessions.len() == 1 { "app" } else { "apps" };

        page.line(Rect::new(PAD, y, 70, ROW), "Sharing", Tone::Primary);
        page.line(
            Rect::new(PAD + 74, y, 80, ROW),
            format!("{} {apps}", sessions.len()),
            Tone::Secondary,
        );
        page.button(
            Rect::new(WIDTH - PAD - 76, y, 76, ROW),
            "Stop all",
            Action::StopAll,
            true,
        );
        y += ROW + 8;

        for session in sessions {
            page.rule(y);
            y += 8;
            y = page.session(session, y, now);
        }

        page.rule(y);
        y += 6;

        page.button(
            Rect::new(PAD - 4, y, WIDTH - 2 * PAD + 8, 28),
            &format!("Saved permissions · {saved}  ›"),
            Action::OpenSaved,
            false,
        );
        page.height = y + 28 + 8;

        page
    }

    fn session(&mut self, session: &Session, mut y: i32, now: Instant) -> i32 {
        let name = match (session.app.as_str(), session.direct) {
            ("", true) => "Direct capture",
            ("", false) => "App",
            (name, _) => name,
        };

        self.line(
            Rect::new(PAD, y, WIDTH - 2 * PAD - 64, 18),
            name,
            Tone::Primary,
        );
        self.button(
            Rect::new(WIDTH - PAD - 56, y - 2, 56, 22),
            "Stop",
            Action::Stop(session.id),
            true,
        );
        y += 20;

        self.line(
            Rect::new(PAD, y, WIDTH - 2 * PAD, 16),
            summary(session, now),
            Tone::Secondary,
        );
        y += 18;

        for viewer in &session.viewers {
            self.line(
                Rect::new(PAD + 8, y, WIDTH - 2 * PAD - 72, 20),
                format!("Other viewer · {}", viewer.name),
                Tone::Secondary,
            );
            self.button(
                Rect::new(WIDTH - PAD - 48, y, 48, 20),
                "Stop",
                Action::StopViewer {
                    session: session.id,
                    viewer: viewer.id,
                },
                true,
            );
            y += ROW;
        }

        y + 6
    }

    /// Saved permissions: one row per grant with Revoke.
    pub fn saved(grants: &[Grant]) -> Self {
        let mut page = Self::new();
        let mut y = PAD;

        page.button(
            Rect::new(PAD - 4, y, 64, ROW),
            "‹ Back",
            Action::Back,
            false,
        );
        page.line(
            Rect::new(PAD + 68, y, WIDTH - 2 * PAD - 68, ROW),
            "Saved permissions",
            Tone::Primary,
        );
        y += ROW + 8;

        if grants.is_empty() {
            page.rule(y);
            y += 8;
            page.line(
                Rect::new(PAD, y, WIDTH - 2 * PAD, 20),
                "No saved permissions",
                Tone::Secondary,
            );
            y += 28;
        }

        for grant in grants {
            page.rule(y);
            page.line(
                Rect::new(PAD, y + 6, WIDTH - 2 * PAD - 72, 18),
                grant.label.clone(),
                Tone::Primary,
            );
            page.line(
                Rect::new(PAD, y + 25, WIDTH - 2 * PAD - 72, 16),
                format!("{} · {}", grant.app_key, remember(grant.mode)),
                Tone::Secondary,
            );
            page.button(
                Rect::new(WIDTH - PAD - 64, y + 10, 64, ROW),
                "Revoke",
                Action::Revoke(grant.id.clone()),
                false,
            );
            y += SAVED_ROW;
        }

        page.height = y + PAD;

        page
    }

    /// The button under body-space `(x, y)`.
    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.buttons
            .iter()
            .position(|button| button.rect.contains(x, y))
    }
}

/// The Remember wording of a grant's persist mode.
fn remember(mode: u32) -> &'static str {
    match mode {
        2 => "Until I revoke",
        1 => "While app runs",
        _ => "This time",
    }
}

/// "OBS · live 12 min · 964 × 556": source, elapsed time, size.
fn summary(session: &Session, now: Instant) -> String {
    let minutes = now.duration_since(session.started).as_secs() / 60;

    let elapsed = match minutes {
        0 => "live <1 min".to_owned(),
        1..=59 => format!("live {minutes} min"),
        _ => format!("live {}h {:02}m", minutes / 60, minutes % 60),
    };

    let mut parts = Vec::new();

    if !session.source.is_empty() {
        parts.push(session.source.clone());
    }

    parts.push(elapsed);

    if session.size != (0, 0) {
        parts.push(format!("{} × {}", session.size.0, session.size.1));
    }

    if session.paused {
        parts.push("paused".to_owned());
    }

    parts.join(" · ")
}
