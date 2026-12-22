//! One frame of the lock screen: scrim, clock, date, avatar, name, password field.

use super::{
    identity::Identity,
    motion::Levels,
    sign_in::{self, Answer, Control},
};

use stilra_app::text_field::Credential;
use stilra_config::Look;
use stilra_time::LocalTime;
use stilra_ui::{Shapes, Text, TextEdit};

/// One frame of lock-screen content.
///
/// ```ignore
/// let view = View {
///     identity: &account, time: &now, edit: &edit, focused: true, caps: false,
///     note: None, failed: false, shake: 0, pop: 1.0, levels: Levels::SETTLED,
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
    /// Growth of the newest password dot, 0 to 1.
    pub pop: f32,
    /// Entrance or exit progress of the content over the backdrop.
    pub levels: Levels,
}

impl View<'_> {
    pub(super) fn sign_in<'a>(&'a self, reading: &'a [String; 2]) -> sign_in::View<'a> {
        sign_in::View {
            time: &reading[0],
            date: &reading[1],
            user: &self.identity.name,
            picture: self.identity.picture.as_deref(),
            session: "",
            answer: Answer::Secret {
                edit: self.edit,
                caps: self.caps,
            },
            note: self.note.unwrap_or_default(),
            sessions: &[],
            menu: None,
            accounts: None,
            row: None,
            account_control: None,
            sleep: false,
            failed: self.failed,
            shake: self.shake,
            pop: self.pop,
            focus: Control::Answer,
            field_focused: self.focused,
            pointer: None,
            enabled: if self.focused {
                &[Control::Answer]
            } else {
                &[]
            },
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
    pub(super) backdrops: super::shared::Shared,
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
        let text = Text::new(&look.font, &look.mono);

        Self {
            look,
            text,
            shapes: Shapes::default(),
            backdrops: super::shared::Shared::default(),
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
        stilra_app::text_field::pointer(edit, &mut self.text, event)
    }
}
