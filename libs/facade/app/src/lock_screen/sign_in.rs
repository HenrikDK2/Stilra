//! Sign-in panel built from the lock screen's clock and credential widgets.

use super::paint::{Painting, clock};
use crate::Size;
use stilra_time::LocalTime;
use stilra_ui::{
    Brush, Look, Painter, Rect,
    interact::State,
    text::Style,
    widgets::{Button, PasswordField},
};

const NOTE: Style = Style::new(15, 400);

/// Focusable controls, in keyboard traversal order.
///
/// ```
/// use stilra_app::lock_screen::sign_in::Control;
/// assert_eq!(Control::ALL[0], Control::User);
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Control {
    User,
    Session,
    Answer,
    Submit,
    Reboot,
    PowerOff,
}

impl Control {
    pub const ALL: [Self; 6] = [
        Self::User,
        Self::Session,
        Self::Answer,
        Self::Submit,
        Self::Reboot,
        Self::PowerOff,
    ];
}

/// Text shown in the answer field.
///
/// ```
/// use stilra_app::lock_screen::sign_in::Answer;
/// let answer = Answer::Secret { dots: 3, caps: false };
/// ```
pub enum Answer<'a> {
    Secret { dots: usize, caps: bool },
    Visible(&'a str),
    Hidden,
}

/// A sign-in frame and its hit test share the same control bounds.
///
/// ```
/// use stilra_app::{Size, lock_screen::sign_in::Layout};
/// assert!(Layout::new(Size::new(800, 600)).hit(0, 0).is_none());
/// ```
pub struct Layout {
    clock: Rect,
    date: Rect,
    user: Rect,
    session: Rect,
    note: Rect,
    answer: Rect,
    submit: Rect,
    reboot: Rect,
    power: Rect,
}

impl Layout {
    pub fn new(size: Size) -> Self {
        let width = size.width as i32;
        let height = size.height as i32;
        let panel_width = (width - 24).clamp(2, 360);
        let x = (width - panel_width) / 2;
        let top = ((height - 388) / 2).max(0);
        let clock = Rect::new(0, top, width, 104);
        let date = Rect::new(0, clock.bottom(), width, 30);
        let user = Rect::new(x, date.bottom() + 16, panel_width, 38);
        let session = user.offset(0, 44);
        let note = Rect::new(x, session.bottom() + 10, panel_width, 54);
        let answer = Rect::new(x, note.bottom(), panel_width, 42);
        let button_width = panel_width / 3;
        let submit = Rect::new(x, answer.bottom() + 12, button_width, 36);
        let reboot = Rect::new(x + button_width + 4, submit.y, button_width - 4, 36);
        let power = Rect::new(reboot.right() + 4, submit.y, button_width - 4, 36);

        Self {
            clock,
            date,
            user,
            session,
            note,
            answer,
            submit,
            reboot,
            power,
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Control> {
        Control::ALL
            .into_iter()
            .find(|&id| self.bounds(id).contains(x, y))
    }

    fn bounds(&self, id: Control) -> Rect {
        match id {
            Control::User => self.user,
            Control::Session => self.session,
            Control::Answer => self.answer,
            Control::Submit => self.submit,
            Control::Reboot => self.reboot,
            Control::PowerOff => self.power,
        }
    }
}

/// Content for the sign-in panel. The caller owns focus and authentication.
///
/// ```ignore
/// painting.sign_in(pixels, size, &view);
/// ```
pub struct View<'a> {
    pub time: &'a LocalTime,
    pub user: &'a str,
    pub session: &'a str,
    pub answer: Answer<'a>,
    pub note: &'a str,
    pub submit: &'a str,
    pub failed: bool,
    pub focus: Control,
    pub enabled: &'a [Control],
}

impl Painting {
    /// Use system colors and built-in fonts for the login screen.
    pub fn for_greeter() -> Self {
        Self::with_look(Look {
            theme: stilra_ui::Theme::for_greeter(),
            ..Look::default()
        })
    }

    /// Draw a frame into output-sized scratch pixels.
    pub fn sign_in(&mut self, pixels: &mut [u32], size: Size, view: &View) {
        let layout = Layout::new(size);
        let background = self.look.theme.greeter_background.premultiplied_argb();
        pixels.fill(background | 0xff00_0000);
        let mut painter = Painter::new(
            pixels,
            (size.width as i32, size.height as i32),
            1,
            &mut self.shapes,
        );
        let mut brush = Brush::new(&mut painter, &mut self.text, &self.look.theme);
        clock(&mut brush, view.time, layout.clock, layout.date);

        let color = if view.failed {
            brush.theme.danger
        } else {
            brush.theme.text2
        };
        brush.paragraph(view.note, NOTE, layout.note, 3, color);

        for (id, label) in [
            (Control::User, view.user),
            (Control::Session, view.session),
            (Control::Submit, view.submit),
            (Control::Reboot, "Restart"),
            (Control::PowerOff, "Power off"),
        ] {
            let button = Button::new(layout.bounds(id), label);

            let button = if id == Control::Submit {
                button.primary()
            } else {
                button
            };
            button.paint(&mut brush, view.state(id));
        }

        let state = view.state(Control::Answer);

        match view.answer {
            Answer::Secret { dots, caps } => {
                PasswordField::new(layout.answer, dots)
                    .caps_lock(caps)
                    .paint(&mut brush, state);
            }
            Answer::Visible(text) => {
                Button::new(layout.answer, text).paint(&mut brush, state);
            }
            Answer::Hidden => {}
        }
    }
}

impl View<'_> {
    fn state(&self, id: Control) -> State {
        State {
            focus: self.focus == id,
            disabled: !self.enabled.contains(&id),
            ..State::default()
        }
    }
}
