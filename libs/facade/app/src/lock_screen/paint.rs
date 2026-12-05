//! One frame of the lock screen: scrim, clock, date, avatar, name, password field.

use super::identity::{AVATAR, Identity};
use stilra_time::LocalTime;
use stilra_ui::{
    Brush, Look, Painter, Rect, Shapes, Text, interact::State, text::Style, widgets::PasswordField,
};

const CLOCK: Style = Style::new(96, 300);
const DATE: Style = Style::new(22, 400);
const NAME: Style = Style::new(18, 500);
const NOTE: Style = Style::new(14, 400);
const INITIAL: Style = Style::new(40, 500);

const FIELD_WIDTH: i32 = 280;
const FIELD_HEIGHT: i32 = 44;

/// One frame of lock-screen content.
///
/// ```ignore
/// let view = View {
///     identity: &account, time: &now, dots: 0, caps: false,
///     note: None, failed: false, shake: 0,
/// };
/// ```
pub struct View<'a> {
    pub identity: &'a Identity,
    pub time: &'a LocalTime,
    pub dots: usize,
    pub caps: bool,
    /// Line under the field: a failure or a hint.
    pub note: Option<&'a str>,
    pub failed: bool,
    /// Horizontal field offset of the shake animation.
    pub shake: i32,
}

/// Where each element sits, from the top of the screen down.
struct Layout {
    clock: Rect,
    date: Rect,
    avatar: Rect,
    name: Rect,
    field: Rect,
    note: Rect,
}

impl Layout {
    fn new(width: i32, height: i32) -> Self {
        let side = AVATAR as i32;
        let clock = Rect::new(0, height / 8, width, 110);
        let date = Rect::new(0, clock.bottom(), width, 30);
        let avatar = Rect::new(width / 2 - side / 2, date.bottom() + 36, side, side);
        let name = Rect::new(0, avatar.bottom() + 10, width, 28);
        let field_x = width / 2 - FIELD_WIDTH / 2;
        let field = Rect::new(field_x, name.bottom() + 14, FIELD_WIDTH, FIELD_HEIGHT);
        let note = Rect::new(0, field.bottom() + 10, width, 22);

        Self {
            clock,
            date,
            avatar,
            name,
            field,
            note,
        }
    }
}

/// Fonts, theme and cached shapes shared by every frame.
///
/// ```ignore
/// let mut painting = Painting::default();
/// screen.draw(size, memory, &mut painting, &view, background);
/// ```
pub struct Painting {
    pub(super) look: Look,
    pub(super) text: Text,
    pub(super) shapes: Shapes,
}

impl Default for Painting {
    fn default() -> Self {
        Self::new()
    }
}

impl Painting {
    pub fn new() -> Self {
        let look = match Look::load_theme(None) {
            Ok(source) => Look::parse(&source),
            Err(error) => {
                eprintln!("lock: cannot load theme defaults: {error}");
                Look::load()
            }
        };

        Self::from_look(look)
    }

    /// Use the caller’s theme and fonts.
    pub fn from_look(look: Look) -> Self {
        let text = Text::from_look(&look);

        Self {
            look,
            text,
            shapes: Shapes::default(),
        }
    }

    /// Background fill behind the lock wallpaper.
    pub fn background(&self) -> u32 {
        self.look.theme.lock_background.premultiplied_argb() & 0x00ff_ffff
    }

    pub(super) fn frame(&mut self, pixels: &mut [u32], size: (i32, i32), view: &View) {
        let layout = Layout::new(size.0, size.1);

        if let Some(picture) = &view.identity.picture {
            blend_circle(pixels, size.0 as usize, layout.avatar, picture);
        }

        let mut painter = Painter::new(pixels, size, 1, &mut self.shapes);
        let mut brush = Brush::new(&mut painter, &mut self.text, &self.look.theme);

        paint_text(&mut brush, &layout, view);

        let state = State {
            focus: true,
            ..State::default()
        };

        PasswordField::new(layout.field, view.dots)
            .caps_lock(view.caps)
            .error(view.failed)
            .offset(view.shake)
            .paint(&mut brush, state);
    }
}

/// Shared clock and date.
pub(super) fn clock(brush: &mut Brush, time: &LocalTime, clock: Rect, date: Rect) {
    let hours = format!("{:02}:{:02}", time.hour, time.minute);
    brush.caption(&hours, CLOCK, clock, brush.theme.text1);
    brush.caption(&time.date.long_date(), DATE, date, brush.theme.text2);
}

fn paint_text(brush: &mut Brush, layout: &Layout, view: &View) {
    let theme = brush.theme;
    clock(brush, view.time, layout.clock, layout.date);
    brush.painter.caption(
        brush.text,
        &view.identity.name,
        NAME,
        layout.name,
        theme.text1,
    );

    if view.identity.picture.is_none() {
        let circle = layout.avatar;
        let initial = view.identity.initial();

        brush.painter.fill(circle, circle.width / 2, theme.accent);
        brush.painter.caption(
            brush.text,
            &initial,
            INITIAL,
            circle.offset(0, 8),
            theme.ink,
        );
    }

    if let Some(note) = view.note {
        let color = if view.failed {
            theme.danger
        } else {
            theme.text2
        };

        brush
            .painter
            .caption(brush.text, note, NOTE, layout.note, color);
    }
}

/// Blends the square `picture` into `pixels` (`stride` wide) inside `rect`, masked to a circle.
fn blend_circle(pixels: &mut [u32], stride: usize, rect: Rect, picture: &[u32]) {
    let radius = AVATAR as f32 / 2.0;

    for (index, pixel) in picture.iter().enumerate() {
        let x = (index % AVATAR) as f32 + 0.5;
        let y = (index / AVATAR) as f32 + 0.5;
        let distance = ((x - radius).powi(2) + (y - radius).powi(2)).sqrt();

        // One pixel of edge falloff keeps the circle smooth.
        let cover = (radius - distance + 0.5).clamp(0.0, 1.0);

        if cover == 0.0 {
            continue;
        }

        let row = rect.y + (index / AVATAR) as i32;
        let column = rect.x + (index % AVATAR) as i32;

        if row < 0 || column < 0 || column as usize >= stride {
            continue;
        }

        if let Some(below) = pixels.get_mut(row as usize * stride + column as usize) {
            *below = mix(*below, *pixel, cover);
        }
    }
}

/// `top` over `bottom` by `cover`, both opaque.
fn mix(bottom: u32, top: u32, cover: f32) -> u32 {
    let channel = |shift: u32| {
        let over = (top >> shift & 255) as f32;
        let under = (bottom >> shift & 255) as f32;

        ((over * cover + under * (1.0 - cover)) as u32) << shift
    };

    0xff00_0000 | channel(16) | channel(8) | channel(0)
}
