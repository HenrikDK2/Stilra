//! Consent dialog for direct capture clients: Deny focused, Allow arms later.
use super::{
    keys::Reply,
    ui::{
        dialog,
        geom::Rect,
        input::{Key, Pointer},
        painter::{Painter, State},
        text::Style,
        widgets::{Kind, SMALL, segments},
    },
};

use shared_keymap::keysyms::{ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, TAB};

const SIZE: (i32, i32) = (560, 330);
const TITLE: Style = Style::new(17, 650);

/// Time before Allow answers, so a stray key cannot grant capture.
pub const ARM_MS: u64 = 500;

pub struct Consent {
    pub exe: String,
    pub app_id: String,
    /// "Screen" or "Window".
    pub kind: &'static str,
    pub label: String,
    pub armed: bool,
    pub allow_focused: bool,
    /// Remember segment: 0 this time, 1 while client runs, 2 always.
    pub remember: usize,
    hover: Option<Button>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Button {
    Deny,
    Allow,
    Remember(usize),
}

pub enum Decision {
    Allow(usize),
    Deny,
}

struct Areas {
    dialog: Rect,
    remember: Rect,
    deny: Rect,
    allow: Rect,
}

fn areas(width: i32, height: i32) -> Areas {
    let dialog = dialog::frame(width, height, SIZE, 16);

    Areas {
        dialog,
        remember: Rect::new(dialog.x + 24, dialog.y + 196, 360, 32),
        deny: Rect::new(
            dialog.right() - 24 - 110 - 12 - 110,
            dialog.bottom() - 62,
            110,
            40,
        ),
        allow: Rect::new(dialog.right() - 24 - 110, dialog.bottom() - 62, 110, 40),
    }
}

impl Consent {
    pub fn new(exe: String, app_id: String, kind: &'static str, label: String) -> Self {
        Self {
            exe,
            app_id,
            kind,
            label,
            armed: false,
            allow_focused: false,
            remember: 0,
            hover: None,
        }
    }

    /// Name shown for the client: its app id, else the executable name.
    pub fn name(&self) -> &str {
        let source = if self.app_id.is_empty() {
            &self.exe
        } else {
            &self.app_id
        };

        source.rsplit('/').next().unwrap_or(source)
    }

    pub fn key(&mut self, key: &Key) -> (Reply, Option<Decision>) {
        let decision = match key.sym {
            ESCAPE => Some(Decision::Deny),
            RETURN | KP_ENTER => self.activate(self.allow_focused),
            TAB | LEFT | RIGHT => {
                self.allow_focused = !self.allow_focused;

                None
            }
            _ => None,
        };

        (Reply::Redraw, decision)
    }

    fn activate(&self, allow: bool) -> Option<Decision> {
        match (allow, self.armed) {
            (false, _) => Some(Decision::Deny),
            (true, true) => Some(Decision::Allow(self.remember)),
            (true, false) => None,
        }
    }

    pub fn pointer(
        &mut self,
        width: i32,
        height: i32,
        event: Pointer,
    ) -> (Reply, Option<Decision>) {
        let areas = areas(width, height);
        let at = |x: i32, y: i32| {
            if areas.deny.contains(x, y) {
                Some(Button::Deny)
            } else if areas.allow.contains(x, y) {
                Some(Button::Allow)
            } else {
                segments(areas.remember, 3)
                    .iter()
                    .position(|cell| cell.contains(x, y))
                    .map(Button::Remember)
            }
        };

        match event {
            Pointer::Move(x, y) => {
                let now = at(x, y);
                let changed = now != self.hover;

                self.hover = now;

                (if changed { Reply::Redraw } else { Reply::None }, None)
            }
            Pointer::Down(x, y) => match at(x, y) {
                Some(Button::Deny) => (Reply::Redraw, self.activate(false)),
                Some(Button::Allow) => (Reply::Redraw, self.activate(true)),
                Some(Button::Remember(index)) => {
                    self.remember = index;

                    (Reply::Redraw, None)
                }
                None => (Reply::None, None),
            },
            _ => (Reply::None, None),
        }
    }

    pub fn paint(&self, painter: &mut Painter<'_>, width: i32, height: i32) {
        let areas = areas(width, height);
        let theme = painter.theme;
        let dialog = areas.dialog;

        painter.dialog(dialog);

        let title = format!("{} wants to capture {}", self.name(), self.label);
        let title = painter.text.ellipsize(&title, TITLE, dialog.width - 48);

        painter.label(&title, TITLE, dialog.x + 24, dialog.y + 22, theme.text1);

        let detail = format!(
            "{} · It captures the screen itself, without the share dialog.",
            self.exe
        );
        let detail = painter.text.ellipsize(&detail, SMALL, dialog.width - 48);

        painter.label(&detail, SMALL, dialog.x + 24, dialog.y + 52, theme.text3);

        painter.row(
            Rect::new(dialog.x + 24, dialog.y + 92, dialog.width - 48, 20),
            "Source",
            &format!("{} {}", self.kind, self.label),
        );

        let note = Rect::new(dialog.x + 24, dialog.y + 124, dialog.width - 48, 40);

        painter.paragraph(
            "While it captures, the LIVE chip stays in the panel. Stop it there at any time.",
            SMALL,
            note,
            2,
            theme.text2,
        );
        painter.label(
            "Remember",
            SMALL,
            areas.remember.x,
            areas.remember.y - 20,
            theme.text3,
        );

        let labels = ["This time", "While app runs", "Always"];

        painter.segmented(areas.remember, &labels, self.remember, None);
        painter.label(
            "Allow is ready after half a second",
            SMALL,
            dialog.x + 24,
            dialog.bottom() - 50,
            theme.text3,
        );

        let deny = State {
            hover: self.hover == Some(Button::Deny),
            focus: !self.allow_focused,
            ..State::default()
        };

        let allow = State {
            hover: self.hover == Some(Button::Allow),
            focus: self.allow_focused,
            disabled: !self.armed,
            ..State::default()
        };

        painter.button(areas.deny, "Deny", Kind::Secondary, deny);
        painter.button(areas.allow, "Allow", Kind::Primary, allow);
    }
}
