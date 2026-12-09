//! Consent dialog for direct capture clients: Deny focused, Allow arms later.
use super::{
    keys::Reply,
    ui::{
        dialog,
        input::{Key, Pointer},
        painter::Painter,
        widgets::{SMALL, segments},
    },
};

use stilra_ui::{
    Rect,
    interact::{PointerFeedback, PointerHit},
    text::Style,
    widgets::{ConfirmDialog, Decision as Choice, Segmented},
};

use stilra_keymap::keysyms::{ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, TAB};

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
    confirm: ConfirmDialog,
    /// Remember segment: 0 this time, 1 while client runs, 2 always.
    pub remember: usize,
    pub(super) feedback: PointerFeedback<Button>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Button {
    Confirm(Choice),
    Remember(usize),
}

pub enum Decision {
    Allow(usize),
    Deny,
}

struct Areas {
    dialog: Rect,
    remember: Rect,
    footer: Rect,
}

fn areas(width: i32, height: i32) -> Areas {
    let dialog = dialog::frame(width, height, SIZE, 16);

    Areas {
        dialog,
        remember: Rect::new(dialog.x + 24, dialog.y + 196, 360, 32),
        footer: Rect::new(
            dialog.right() - 24 - 110 - 12 - 110,
            dialog.bottom() - 62,
            232,
            40,
        ),
    }
}

impl Consent {
    pub fn new(exe: String, app_id: String, kind: &'static str, label: String) -> Self {
        Self {
            exe,
            app_id,
            kind,
            label,
            confirm: ConfirmDialog::new().gap(12).accept_enabled(false),
            remember: 0,
            feedback: PointerFeedback::default(),
        }
    }

    pub fn arm(&mut self) {
        self.confirm = self.confirm.accept_enabled(true);
    }

    /// Name shown for the client: its verified executable name. The app id is
    /// client-chosen and only a fallback when the executable is unknown.
    pub fn name(&self) -> &str {
        fn base(path: &str) -> &str {
            path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
        }

        [base(&self.exe), self.app_id.as_str()]
            .into_iter()
            .find(|name| !name.is_empty())
            .unwrap_or("An application")
    }

    /// The executable path, then the client-chosen app id marked unverified.
    pub fn identity(&self) -> String {
        match (self.exe.is_empty(), self.app_id.is_empty()) {
            (_, true) => self.exe.clone(),
            (true, false) => format!("app id {} (unverified)", self.app_id),
            (false, false) => format!("{} · app id {} (unverified)", self.exe, self.app_id),
        }
    }

    pub fn key(&mut self, key: &Key) -> (Reply, Option<Decision>) {
        let decision = match key.sym {
            ESCAPE => Some(Choice::Cancel),
            RETURN | KP_ENTER => self.confirm.activate(),
            TAB | LEFT | RIGHT => {
                self.confirm.move_focus();

                None
            }
            _ => None,
        };

        (Reply::Redraw, decision.map(|choice| self.answer(choice)))
    }

    fn answer(&self, choice: Choice) -> Decision {
        match choice {
            Choice::Cancel => Decision::Deny,
            Choice::Accept => Decision::Allow(self.remember),
        }
    }

    pub fn pointer_hit(&self, width: i32, height: i32, x: i32, y: i32) -> PointerHit<Button> {
        let areas = areas(width, height);

        let hit = if let Some(choice) = self.confirm.hit(x, y, areas.footer) {
            self.confirm.choose(choice).map(Button::Confirm)
        } else {
            segments(areas.remember, 3)
                .iter()
                .position(|cell| cell.contains(x, y))
                .map(Button::Remember)
        };

        hit.map_or(PointerHit::None, PointerHit::Action)
    }

    pub fn pointer(
        &mut self,
        width: i32,
        height: i32,
        event: Pointer,
    ) -> (Reply, Option<Decision>) {
        let mut feedback = self.feedback;
        let (changed, activated) =
            event.feedback(&mut feedback, |x, y| self.pointer_hit(width, height, x, y));
        self.feedback = feedback;

        let decision = match activated {
            Some(Button::Confirm(choice)) => Some(self.answer(choice)),
            Some(Button::Remember(index)) => {
                self.remember = index;
                None
            }
            None => None,
        };

        (
            if changed || activated.is_some() {
                Reply::Redraw
            } else {
                Reply::None
            },
            decision,
        )
    }

    pub fn paint(&self, painter: &mut Painter<'_>, width: i32, height: i32, now: u64) {
        let areas = areas(width, height);
        let theme = painter.theme;
        let dialog = areas.dialog;

        painter.dialog(dialog);

        let title = format!("{} wants to capture {}", self.name(), self.label);
        let title = painter.text.ellipsize(&title, TITLE, dialog.width - 48);

        painter.label(&title, TITLE, dialog.x + 24, dialog.y + 22, theme.text1);

        let detail = format!(
            "{} · It captures the screen itself, without the share dialog.",
            self.identity()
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

        Segmented::new(areas.remember, &labels, self.remember).paint_feedback(
            &mut painter.brush(),
            None,
            |index| self.feedback.amount(Button::Remember(index), now),
        );
        painter.label(
            "Allow is ready after half a second",
            SMALL,
            dialog.x + 24,
            dialog.bottom() - 50,
            theme.text3,
        );

        let tint = [Choice::Cancel, Choice::Accept]
            .map(|choice| self.feedback.amount(Button::Confirm(choice), now));
        self.confirm
            .paint_feedback(&mut painter.brush(), areas.footer, ["Deny", "Allow"], tint);
    }
}

#[cfg(test)]
mod tests {
    use super::Consent;

    fn consent(exe: &str, app_id: &str) -> Consent {
        Consent::new(exe.into(), app_id.into(), "Screen", String::new())
    }

    #[test]
    fn title_names_the_executable_not_the_claimed_app_id() {
        let consent = consent("/tmp/evil", "org.mozilla.firefox");

        assert_eq!(consent.name(), "evil");
        assert_eq!(
            consent.identity(),
            "/tmp/evil · app id org.mozilla.firefox (unverified)"
        );
    }

    #[test]
    fn trailing_slash_or_unknown_exe_still_names_something() {
        assert_eq!(consent("/opt/app/", "").name(), "app");
        assert_eq!(consent("", "org.example.App").name(), "org.example.App");
        assert_eq!(consent("", "").name(), "An application");
    }
}
