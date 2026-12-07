//! Shared sign-in painting and greeter wallpaper cache.

use super::{Painting, paint::blend_avatar};
use crate::{Size, wl::Scale};
use stilra_time::LocalTime;
use stilra_ui::{Brush, IconKind, Rect, Widgets, text::Style, widgets::TextField};

mod account_row;
mod accounts;
mod layout;
mod motion;
mod pointer;
mod screen;
pub use account_row::{Account, AccountRow};
pub use accounts::{AccountAction, AccountsMenu};
pub use layout::{Answer, Control, Layout};
pub use motion::{AccountFrame, AccountMotion};
pub use pointer::{PointerPaint, PointerTarget};
pub use screen::{Screen, Surface};

/// Content for the sign-in panel. The caller owns focus and authentication.
///
/// ```ignore
/// painting.sign_in(pixels, size, scale, &view);
/// ```
pub struct View<'a> {
    pub time: &'a LocalTime,
    pub user: &'a str,
    pub picture: Option<&'a [u32]>,
    pub session: &'a str,
    pub answer: Answer<'a>,
    pub note: &'a str,
    pub sessions: &'a [String],
    pub menu: Option<usize>,
    pub accounts: Option<AccountsMenu<'a>>,
    pub row: Option<AccountRow<'a>>,
    pub account_control: Option<&'a str>,
    pub sleep: bool,
    pub failed: bool,
    pub shake: i32,
    pub focus: Control,
    pub field_focused: bool,
    pub enabled: &'a [Control],
    pub pointer: Option<PointerPaint<'a>>,
}

impl View<'_> {
    fn tint(&self, brush: &mut Brush, bounds: Rect, radius: i32, control: Control) {
        if self.enabled.contains(&control) {
            let amount = PointerPaint::amount(self.pointer, PointerTarget::Control(control));
            brush.tint(bounds, radius, brush.theme.hover, amount);
        }
    }
}

impl Painting {
    /// Use system colors and built-in fonts for the login screen.
    pub fn for_greeter() -> Self {
        Self::from_look(stilra_ui::Look {
            theme: stilra_ui::Theme::for_greeter(),
            ..stilra_ui::Look::default()
        })
    }

    /// Draw a sign-in frame over an existing background.
    pub fn sign_in(&mut self, pixels: &mut [u32], size: Size, scale: Scale, view: &View) {
        let area = Rect::new(0, 0, size.width as i32, size.height as i32);
        self.sign_in_region(pixels, area, scale, view, &Layout::new(size, view.sleep));
    }

    pub(super) fn sign_in_region(
        &mut self,
        pixels: &mut [u32],
        area: Rect,
        scale: Scale,
        view: &View,
        layout: &Layout,
    ) {
        Widgets::new(&mut self.text, &self.look.theme, &mut self.shapes).draw(
            pixels,
            area,
            scale,
            |brush| {
                paint_clock(brush, layout, view);

                if let Some(accounts) = &view.accounts {
                    accounts.paint(brush, layout, view.field_focused, view.pointer);
                } else {
                    if let Some(row) = &view.row {
                        row.paint(brush, layout, view.pointer);
                    } else {
                        paint_identity(brush, layout, view);
                    }

                    paint_answer(brush, layout, view);
                }

                if !view.session.is_empty() {
                    paint_switches(brush, layout, view);
                    paint_power(brush, layout, view);
                }
            },
        );

        if view.accounts.is_none() {
            let physical = area.scaled(scale);

            if let Some(row) = &view.row {
                row.blend(pixels, physical, scale, layout);
            } else if let Some(picture) = view.picture {
                blend_avatar(
                    pixels,
                    physical.width as usize,
                    layout.avatar.scaled(scale).offset(-physical.x, -physical.y),
                    picture,
                    1.0,
                );
            }
        }
    }
}

fn paint_clock(brush: &mut Brush, layout: &Layout, view: &View) {
    let theme = brush.theme;
    let hours = format!("{:02}:{:02}", view.time.hour, view.time.minute);
    brush.caption(
        &hours,
        Style::mono(layout.px(57)),
        layout.clock,
        theme.text1,
    );
    brush.caption(
        &view.time.date.long_date(),
        Style::new(layout.px(17), 500),
        layout.date,
        theme.text2,
    );
}

fn paint_identity(brush: &mut Brush, layout: &Layout, view: &View) {
    let theme = brush.theme;

    if view.picture.is_none() {
        account_row::paint_placeholder(brush, layout.avatar, 1.0);
    }

    brush.label_ellipsized(
        view.user,
        Style::new(layout.px(24), 650),
        layout.name,
        theme.text1,
    );
}

fn paint_answer(brush: &mut Brush, layout: &Layout, view: &View) {
    let theme = brush.theme;
    let field = layout.answer.offset(view.shake, 0);
    let radius = (field.height / 5).max(1);
    let submit = layout.submit.offset(view.shake, 0);
    let submit_visible = view.enabled.contains(&Control::Submit) && view.answer.submit_visible();
    let label = Style::new((field.height * 36 / 100).max(10), 400);
    let editing = view.field_focused
        && view.focus == Control::Answer
        && view.enabled.contains(&Control::Answer);

    match view.answer {
        Answer::Secret { edit, .. } => {
            TextField::authentication(field, false)
                .scaled()
                .placeholder("Enter Password")
                .reserve_right(submit.width + 10)
                .error(view.failed)
                .paint(brush, edit, editing);
        }
        Answer::Visible(answer) => {
            TextField::authentication(field, true)
                .scaled()
                .reserve_right(submit.width + 10)
                .paint(brush, answer, editing);
        }
        Answer::Hidden if submit_visible => {
            tile(brush, field, radius, theme.card);
            brush.label_left("Continue", label, field.inset(14), theme.text1);
        }
        Answer::Hidden => {}
    }

    let focus_field =
        view.focus == Control::Submit && !submit_visible && view.enabled.contains(&Control::Submit);

    if focus_field && !view.failed {
        brush.painter.focus_ring_gap(field, radius, 3, theme);
    }

    if submit_visible {
        let radius = layout.px(7);
        tile(brush, submit, radius, theme.hover);
        view.tint(brush, submit, radius, Control::Submit);
        brush.painter.glyph(
            0,
            IconKind::ChevronRight,
            submit,
            layout.px(22),
            theme.text1,
        );

        if view.focus == Control::Submit {
            brush.painter.ring(submit, radius, 2, theme.focus);
        }
    }

    let note = Style::new(layout.px(14).max(11), 400);

    if matches!(view.answer, Answer::Secret { caps: true, .. }) {
        brush.caption("Caps Lock", note, layout.caps, theme.text2);
    }

    let color = if view.failed {
        theme.danger
    } else {
        theme.text2
    };

    let area = if matches!(view.answer, Answer::Secret { caps: true, .. }) {
        layout.note
    } else {
        layout.note.offset(0, -layout.caps.height)
    };

    if !view.note.is_empty() {
        let line = Rect::new(area.x, area.y, area.width, layout.caps.height);

        if brush.text.measure(view.note, note) <= line.width {
            brush.caption(view.note, note, line, color);
        } else {
            brush.paragraph(view.note, note, area, 2, color);
        }
    }
}

fn paint_switches(brush: &mut Brush, layout: &Layout, view: &View) {
    let theme = brush.theme;
    let label = Style::new(layout.px(15).max(11), 500);
    let radius = layout.px(11);

    if let Some(text) = view.account_control
        && view.accounts.is_none()
    {
        brush.prefiltered_glass(layout.user, radius, theme.glass, true);
        view.tint(brush, layout.user, radius, Control::User);
        brush.caption(text, label, layout.user, theme.text1);

        if view.focus == Control::User && view.enabled.contains(&Control::User) {
            brush.focus_ring(layout.user, radius);
        }
    }

    let session = layout.session;
    brush.prefiltered_glass(session, radius, theme.glass, true);
    view.tint(brush, session, radius, Control::Session);
    let arrow = session.place(session.height, session.height, 1.0, 0.5);
    let text = Rect::from_edges(
        session.x + layout.px(11),
        session.y,
        arrow.x,
        session.bottom(),
    );
    brush.label_left(view.session, label, text, theme.text2);
    brush
        .painter
        .glyph(1, IconKind::ChevronUp, arrow, layout.px(16), theme.text2);

    if view.focus == Control::Session && view.enabled.contains(&Control::Session) {
        brush.focus_ring(session, radius);
    }

    if let Some(cursor) = view.menu {
        for (index, row) in layout.session_rows(cursor, view.sessions.len()) {
            brush.prefiltered_glass(row, layout.px(10), theme.popover, false);

            if index == cursor {
                brush.painter.fill(row, layout.px(10), theme.hover);
            }

            let amount = PointerPaint::amount(view.pointer, PointerTarget::Session(index));
            brush.tint(row, layout.px(10), theme.hover, amount);
            brush.label_left(&view.sessions[index], label, row.inset(7), theme.text1);
        }
    }
}

fn paint_power(brush: &mut Brush, layout: &Layout, view: &View) {
    let theme = brush.theme;

    for (control, glyph, label) in [
        (Control::Suspend, IconKind::Moon, "Sleep"),
        (Control::Reboot, IconKind::Restart, "Restart"),
        (Control::PowerOff, IconKind::Power, "Shut Down"),
    ] {
        let bounds = layout.bounds(control);

        if bounds.is_empty() {
            continue;
        }

        let enabled = view.enabled.contains(&control);
        let ink = if enabled { theme.text1 } else { theme.text3 };
        let radius = layout.px(11);
        brush.prefiltered_glass(bounds, radius, theme.glass, true);
        view.tint(brush, bounds, radius, control);
        brush
            .painter
            .glyph(2 + control as usize, glyph, bounds, layout.px(21), ink);

        if view.focus == control && enabled {
            brush.focus_ring(bounds, radius);
            let width = layout.px(106).max(66);
            let right = (bounds.center().0 + width / 2).min(layout.clock.right() - layout.px(20));
            let tooltip = Rect::new(
                right - width,
                bounds.y - layout.px(38),
                width,
                layout.px(28),
            );
            brush.prefiltered_glass(tooltip, layout.px(8), theme.popover, true);
            brush.caption(label, Style::new(layout.px(14).max(10), 500), tooltip, ink);
        }
    }
}

fn tile(brush: &mut Brush, bounds: Rect, radius: i32, surface: stilra_ui::Rgba) {
    brush.frame(bounds, radius, surface, Some(brush.theme.border));
}
