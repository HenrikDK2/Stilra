//! Sign-in panel built from the lock screen's clock and credential widgets.

use super::{Painting, wallpaper::Wallpaper};
use crate::{OutputMemory, Size, wl::Scale};
use stilra_image::BackdropBlur;
use stilra_time::LocalTime;
use stilra_ui::{Brush, IconKind, Painter, Rect, Rgba, text::Style, widgets::PasswordField};

const NOTE: Style = Style::new(14, 400);
const LABEL: Style = Style::new(14, 500);

mod layout;
pub use layout::{Answer, Control, Layout};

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
    pub sessions: &'a [String],
    pub menu: Option<usize>,
    pub switch_user: bool,
    pub failed: bool,
    pub focus: Control,
    pub enabled: &'a [Control],
}

/// Logical dimensions and integer buffer scale of a sign-in surface.
///
/// ```
/// use stilra_app::{Size, wl::Scale, lock_screen::sign_in::Surface};
/// let surface = Surface { size: Size::new(960, 540), scale: Scale::from_integer(2) };
/// ```
pub struct Surface {
    pub size: Size,
    pub scale: Scale,
}

/// Per-output sign-in canvas and wallpaper cache.
///
/// ```ignore
/// screen.draw(surface, memory, &mut painting, &view, revision, wallpaper);
/// ```
#[derive(Default)]
pub struct Screen {
    key: (Size, u64),
    background: Vec<u32>,
    pixels: Vec<u32>,
}

impl Screen {
    pub fn draw(
        &mut self,
        surface: Surface,
        memory: &mut OutputMemory,
        painting: &mut Painting,
        view: &View,
        backdrop: (u64, Option<&Wallpaper>),
    ) {
        let Surface { size, scale } = surface;
        let physical = Size::new(
            scale.physical(size.width as i32) as u32,
            scale.physical(size.height as i32) as u32,
        );
        let (revision, wallpaper) = backdrop;
        let theme = &painting.look.theme;

        if self.key != (physical, revision) {
            self.key = (physical, revision);
            let mut base = theme.glass;
            base.alpha = 255;
            self.background = wallpaper
                .and_then(|image| {
                    BackdropBlur::default()
                        .background(base.premultiplied_argb())
                        .render(
                            &image.0,
                            (physical.width as usize, physical.height as usize),
                        )
                        .ok()
                })
                .unwrap_or_default();
            stilra_ui::wash(&mut self.background, theme.glass);
        }

        if self.background.is_empty() {
            self.pixels.resize(physical.area(), 0);
            gradient(
                &mut self.pixels,
                physical.width as usize,
                theme.glass,
                theme.accent,
            );
        } else {
            self.pixels.clone_from(&self.background);
        }

        painting.sign_in(&mut self.pixels, size, scale, view);
        memory.copy_pixels(0, &self.pixels);
    }
}

fn gradient(pixels: &mut [u32], width: usize, base: Rgba, accent: Rgba) {
    let height = (pixels.len() / width).max(2) - 1;

    for (index, row) in pixels.chunks_exact_mut(width).enumerate() {
        let mut color = base.lerp(accent, 0.025 + 0.085 * index as f32 / height as f32);
        color.alpha = 255;
        row.fill(color.premultiplied_argb());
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
        let layout = Layout::new(size);
        let mut painter = Painter::new(
            pixels,
            (size.width as i32, size.height as i32),
            scale,
            &mut self.shapes,
        );
        let mut brush = Brush::new(&mut painter, &mut self.text, &self.look.theme);
        let theme = brush.theme;
        let hours = format!("{:02}:{:02}", view.time.hour, view.time.minute);
        brush.caption(&hours, Style::new(78, 300), layout.clock, theme.text1);
        brush.caption(
            &view.time.date.long_date(),
            Style::new(18, 400),
            layout.date,
            theme.text2,
        );
        brush.painter.fill(layout.card, 24, theme.glass);
        brush.painter.ring(layout.card, 24, 1, theme.border);
        brush.painter.fill(layout.avatar, 34, theme.accent);
        let initial: String = view
            .user
            .chars()
            .next()
            .into_iter()
            .flat_map(char::to_uppercase)
            .collect();
        brush.caption(&initial, Style::new(30, 500), layout.avatar, theme.ink);
        brush.painter.label_ellipsized(
            brush.text,
            view.user,
            Style::new(19, 500),
            layout.name,
            theme.text1,
        );

        if view.switch_user {
            icon(
                &mut brush,
                &layout,
                view,
                Control::User,
                IconKind::ChevronRight,
                "Switch user",
            );
        }

        paint_answer(&mut brush, &layout, view);
        paint_session(&mut brush, &layout, view);

        for (control, glyph, label) in [
            (Control::Suspend, IconKind::Moon, "Suspend"),
            (Control::Reboot, IconKind::Restart, "Restart"),
            (Control::PowerOff, IconKind::Power, "Power off"),
        ] {
            if control != Control::Suspend || view.enabled.contains(&control) {
                icon(&mut brush, &layout, view, control, glyph, label);
            }
        }
    }
}

fn paint_answer(brush: &mut Brush, layout: &Layout, view: &View) {
    let theme = brush.theme;
    let field = layout.answer;

    match view.answer {
        Answer::Secret { dots, caps } => {
            PasswordField::new(field, dots)
                .reserve_right(46)
                .caps_lock(caps)
                .error(view.failed)
                .paint(brush, Default::default());
        }
        Answer::Visible(answer) => {
            brush.painter.fill(field, 10, theme.card);
            brush.painter.ring(field, 10, 1, theme.border);
            let area = Rect::new(field.x + 14, field.y, field.width - 64, field.height);
            let mut bytes = answer.reveal().into_bytes();
            let text = std::str::from_utf8(&bytes).expect("UTF-8 answer");
            brush.label_left(text, LABEL, area, theme.text1);
            bytes.fill(0);
        }
        Answer::Hidden if view.enabled.contains(&Control::Submit) => {
            brush.painter.fill(field, 10, theme.card);
            brush.label_left("Continue", LABEL, field.inset(14), theme.text2);
        }
        Answer::Hidden => {}
    }

    if view.focus == Control::Answer && !view.failed && view.enabled.contains(&Control::Answer) {
        brush.painter.ring(field, 10, 2, theme.focus);
    }

    if view.enabled.contains(&Control::Submit) {
        let submit = layout.submit;

        if view.focus == Control::Submit {
            brush.painter.focus_ring_gap(submit, 8, 2, theme);
        }

        brush.painter.fill(submit, 8, theme.accent);
        brush
            .painter
            .glyph(0, IconKind::ChevronRight, submit, 20, theme.ink);
    }

    let color = if view.failed {
        theme.danger
    } else {
        theme.text2
    };
    brush.paragraph(view.note, NOTE, layout.note, 2, color);
}

fn paint_session(brush: &mut Brush, layout: &Layout, view: &View) {
    let theme = brush.theme;
    let chip = layout.session;
    brush.painter.fill(chip, 14, theme.glass);
    brush.painter.ring(chip, 14, 1, theme.border);

    if view.focus == Control::Session && view.enabled.contains(&Control::Session) {
        brush.focus_ring(chip, 14);
    }

    let text = Rect::new(chip.x + 12, chip.y, chip.width - 42, chip.height);
    brush
        .painter
        .label_ellipsized(brush.text, view.session, LABEL, text, theme.text1);
    let arrow = Rect::new(chip.right() - 34, chip.y, 28, chip.height);
    brush
        .painter
        .glyph(1, IconKind::ChevronUp, arrow, 16, theme.text2);

    if let Some(cursor) = view.menu {
        for (index, row) in layout.session_rows(cursor, view.sessions.len()) {
            brush.painter.fill(row, 8, theme.popover);

            if index == cursor {
                brush.painter.fill(row, 8, theme.soft);
            }

            let area = Rect::new(row.x + 12, row.y, row.width - 24, row.height);
            brush.painter.label_ellipsized(
                brush.text,
                &view.sessions[index],
                LABEL,
                area,
                theme.text1,
            );
        }
    }
}

fn icon(
    brush: &mut Brush,
    layout: &Layout,
    view: &View,
    control: Control,
    glyph: IconKind,
    label: &str,
) {
    let theme = brush.theme;
    let bounds = layout.bounds(control);
    let enabled = view.enabled.contains(&control);
    let ink = if enabled { theme.text1 } else { theme.text3 };
    brush.painter.fill(bounds, 12, theme.glass);
    brush.painter.ring(bounds, 12, 1, theme.border);
    brush
        .painter
        .glyph(2 + control as usize, glyph, bounds, 19, ink);

    if view.focus == control && enabled {
        brush.focus_ring(bounds, 12);
        let right = bounds.right().min(layout.clock.width - 12).max(114);
        let tooltip = Rect::new(right - 110, bounds.y - 38, 110, 30);
        brush.painter.fill(tooltip, 9, theme.popover);
        brush.caption(label, NOTE, tooltip, theme.text1);
    }
}
