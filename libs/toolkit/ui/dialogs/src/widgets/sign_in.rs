//! Sign-in surface shared by the lock screen and the greeter: clock, identity or account row,
//! answer field, session and power controls. The caller owns authentication, focus and input.

use super::{Avatar, Button, Clock, Kind, Widgets};
use crate::{Rect, Scale, Shapes, Text, TextStorage, Theme, interact::State};

mod account_row;
mod accounts;
mod answer;
mod controls;
mod layout;

pub use account_row::{Account, AccountRow};
pub use accounts::{AccountAction, AccountsMenu, OTHER_USER};
pub use layout::{Answer, Control, Layout};

/// An enabled action on the sign-in surface.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PointerTarget {
    Control(Control),
    Carousel(usize),
    Account(AccountAction),
    Session(usize),
}

/// Pointer feedback sampled for one sign-in output `O`.
pub type PointerPaint<'a, O> = crate::interact::PointerPaint<'a, (O, PointerTarget), O>;

/// Content for the sign-in panel. `S` is the answer's text storage: the credential stays with
/// the caller and is only drawn masked.
pub struct View<'a, S: TextStorage, O> {
    /// Formatted clock reading, e.g. `12:45`.
    pub time: &'a str,
    /// Formatted long date.
    pub date: &'a str,
    pub user: &'a str,
    pub picture: Option<&'a [u32]>,
    pub session: &'a str,
    pub answer: Answer<'a, S>,
    pub note: &'a str,
    pub sessions: &'a [String],
    pub menu: Option<usize>,
    pub accounts: Option<AccountsMenu<'a>>,
    pub row: Option<AccountRow<'a>>,
    pub account_control: Option<&'a str>,
    pub sleep: bool,
    pub failed: bool,
    pub shake: i32,
    /// Growth of the newest password dot, 0 to 1; 1 when settled.
    pub pop: f32,
    pub focus: Control,
    pub field_focused: bool,
    pub enabled: &'a [Control],
    pub pointer: Option<PointerPaint<'a, O>>,
}

/// Side of the square account pictures passed in [`View::picture`] and [`Account::picture`].
pub const PICTURE_SIDE: usize = 192;

impl<S: TextStorage, O: Copy + Eq> View<'_, S, O> {
    /// Button chrome for `control`: eased hover while enabled, focus ring while focused.
    fn button(
        &self,
        bounds: Rect,
        radius: i32,
        kind: Kind,
        control: Control,
    ) -> (Button<'static>, State) {
        let enabled = self.enabled.contains(&control);
        let amount = PointerPaint::amount_in(self.pointer, PointerTarget::Control(control));
        let state = State {
            focus: self.focus == control && enabled,
            disabled: !enabled,
            ..State::default()
        };

        (
            Button::new(bounds, "")
                .kind(kind)
                .radius(radius)
                .eased_tint(amount),
            state,
        )
    }

    fn paint_button(
        &self,
        brush: &mut super::Brush,
        bounds: Rect,
        radius: i32,
        kind: Kind,
        control: Control,
    ) {
        let (button, state) = self.button(bounds, radius, kind, control);
        button.backdrop(brush, state);
        button.hover(brush, state);
        button.focus(brush, state);
    }

    /// Paint the `area` band of the sign-in surface into `pixels`, then blend the account
    /// pictures.
    pub fn paint(
        &self,
        target: (&mut Text, &Theme, &mut Shapes),
        pixels: &mut [u32],
        area: Rect,
        scale: Scale,
        layout: &Layout,
    ) {
        let (text, theme, shapes) = target;
        Widgets::new(text, theme, shapes).draw(pixels, area, scale, |brush| {
            Clock::new(self.time, self.date, layout.clock, layout.date)
                .sizes(layout.px(57), layout.px(17))
                .paint(brush);

            if let Some(accounts) = &self.accounts {
                accounts.paint(brush, layout, self.field_focused, self.pointer);
            } else {
                if let Some(row) = &self.row {
                    row.paint(brush, layout, self.pointer);
                } else {
                    answer::paint_identity(brush, layout, self);
                }

                answer::paint_answer(brush, layout, self);
            }

            if !self.session.is_empty() {
                controls::paint_switches(brush, layout, self);
                controls::paint_power(brush, layout, self);
            }
        });

        if self.accounts.is_none() {
            let physical = area.scaled(scale);

            if let Some(row) = &self.row {
                row.blend(pixels, physical, scale, layout);
            } else if let Some(picture) = self.picture {
                Avatar::blend(
                    pixels,
                    physical.width as usize,
                    layout.avatar.scaled(scale).offset(-physical.x, -physical.y),
                    picture,
                    PICTURE_SIDE,
                    1.0,
                );
            }
        }
    }
}
