//! One frame of the lock screen: scrim, clock, date, avatar, name, password field.

use super::{
    identity::{AVATAR, Identity},
    sign_in::{self, Answer, Control},
};

use crate::{Size, text_field::Credential};
use stilra_time::LocalTime;
use stilra_ui::{Look, Rect, Shapes, Text, TextEdit};

/// One frame of lock-screen content.
///
/// ```ignore
/// let view = View {
///     identity: &account, time: &now, edit: &edit, focused: true, caps: false,
///     note: None, failed: false, shake: 0,
/// };
/// ```
pub struct View<'a> {
    pub identity: &'a Identity,
    pub time: &'a LocalTime,
    pub edit: &'a TextEdit<Credential>,
    pub focused: bool,
    pub caps: bool,
    /// Line under the field: a failure or a hint.
    pub note: Option<&'a str>,
    pub failed: bool,
    /// Horizontal field offset of the shake animation.
    pub shake: i32,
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
                stilra_log::warn!("app", "lock: cannot load theme defaults: {error}");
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

    pub fn text_pointer(
        &mut self,
        edit: &mut TextEdit<impl stilra_ui::TextStorage>,
        event: stilra_wlclient::PointerEvent,
    ) -> bool {
        crate::text_field::pointer(edit, &mut self.text, event)
    }

    pub(super) fn frame(&mut self, pixels: &mut [u32], size: Size, view: &View) {
        self.sign_in(
            pixels,
            size,
            1.into(),
            &sign_in::View {
                time: view.time,
                user: &view.identity.name,
                picture: view.identity.picture.as_deref(),
                session: "",
                answer: Answer::Secret {
                    edit: view.edit,
                    caps: view.caps,
                },
                note: view.note.unwrap_or_default(),
                sessions: &[],
                menu: None,
                accounts: None,
                row: None,
                account_control: None,
                sleep: false,
                failed: view.failed,
                shake: view.shake,
                focus: Control::Answer,
                field_focused: view.focused,
                pointer: None,
                enabled: if view.focused {
                    &[Control::Answer]
                } else {
                    &[]
                },
            },
        );
    }
}

/// Resample the account picture into a physical-pixel rounded tile.
pub(super) fn blend_avatar(
    pixels: &mut [u32],
    stride: usize,
    rect: Rect,
    picture: &[u32],
    opacity: f32,
) {
    if stride == 0 || rect.is_empty() || picture.len() != AVATAR * AVATAR {
        return;
    }

    let output = Rect::new(0, 0, stride as i32, (pixels.len() / stride) as i32);
    let clip = rect.intersection(output);
    let radius = rect.width.min(rect.height) as f32 / 2.0;
    let inside = (radius - 0.5).powi(2);
    let outside = (radius + 0.5).powi(2);

    for row in clip.y..clip.bottom() {
        let y = row - rect.y;
        let source_y = y as usize * AVATAR / rect.height as usize;
        let dy = (radius - y.min(rect.height - 1 - y) as f32 - 0.5)
            .max(0.0)
            .powi(2);
        let row_start = row as usize * stride;

        for column in clip.x..clip.right() {
            let x = column - rect.x;
            let source_x = x as usize * AVATAR / rect.width as usize;
            let dx = (radius - x.min(rect.width - 1 - x) as f32 - 0.5).max(0.0);
            let distance = dx * dx + dy;

            if distance < outside {
                let top = picture[source_y * AVATAR + source_x];
                let below = &mut pixels[row_start + column as usize];
                *below = if distance <= inside && opacity == 1.0 {
                    top
                } else if distance <= inside {
                    mix(*below, top, opacity)
                } else {
                    mix(*below, top, (radius + 0.5 - distance.sqrt()) * opacity)
                };
            }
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
