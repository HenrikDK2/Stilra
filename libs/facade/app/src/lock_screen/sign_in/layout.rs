use crate::Size;
use crate::text_field::Credential;
use stilra_ui::{Rect, TextEdit};

const SESSION_ROWS: usize = 6;

/// Controls shared by painting and hit testing.
///
/// ```text
/// use stilra_app::lock_screen::sign_in::Control;
/// assert!(Control::ALL.contains(&Control::User));
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Control {
    User,
    Session,
    Answer,
    Submit,
    Reboot,
    PowerOff,
    Suspend,
}

impl Control {
    pub const ALL: [Self; 7] = [
        Self::User,
        Self::Session,
        Self::Submit,
        Self::Answer,
        Self::Reboot,
        Self::PowerOff,
        Self::Suspend,
    ];
}

/// Text shown in the answer field.
///
/// ```
/// use stilra_app::lock_screen::sign_in::Answer;
/// let edit = stilra_app::text_field::Credential::field(2048);
/// let answer = Answer::Secret { edit: &edit, caps: false };
/// ```
pub enum Answer<'a> {
    Secret {
        edit: &'a TextEdit<Credential>,
        caps: bool,
    },
    Visible(&'a TextEdit<Credential>),
    Hidden,
}

impl Answer<'_> {
    /// Whether a credential has text to submit, or the prompt needs acknowledgement.
    pub fn submit_visible(&self) -> bool {
        match self {
            Self::Secret { edit, .. } => !edit.is_empty(),
            Self::Visible(value) => !value.is_empty(),
            Self::Hidden => true,
        }
    }
}

/// A sign-in frame and its hit test share the same control bounds.
///
/// ```text
/// use stilra_app::{Size, lock_screen::sign_in::Layout};
/// assert!(Layout::new(Size::new(800, 600), true).hit(0, 0, false).is_none());
/// ```
pub struct Layout {
    pub(super) clock: Rect,
    pub(super) card: Rect,
    pub(super) avatar: Rect,
    pub(super) name: Rect,
    height: i32,
    menu: Rect,
    suspend: Rect,
    pub(super) date: Rect,
    pub(super) user: Rect,
    pub(super) session: Rect,
    pub(super) caps: Rect,
    pub(super) note: Rect,
    pub(super) answer: Rect,
    pub(super) submit: Rect,
    reboot: Rect,
    power: Rect,
}

impl Layout {
    /// The clock and date sit above the card. Include space for glyphs whose
    /// ink extends beyond their line box.
    pub fn clock_region(size: Size) -> Rect {
        let layout = Self::new(size, false);
        Rect::new(
            0,
            0,
            size.width as i32,
            layout.date.bottom() + layout.clock.height,
        )
    }

    pub fn new(size: Size, sleep: bool) -> Self {
        let width = size.width as i32;
        let height = size.height as i32;
        let unit = height.min(1800);
        let px = |value: i32| (unit * value / 1000_i32).max(1);
        let centered = |y, w: i32, h| Rect::new((width - w.min(width)) / 2, y, w.min(width), h);
        let clock = centered(px(95), width, px(66));
        let date = centered(clock.bottom() + px(2), width, px(24));
        let card = centered((height - px(338)) / 2, px(408), px(338));
        let avatar_side = px(100).min(card.width);
        let avatar = centered(card.y + px(24), avatar_side, avatar_side);
        let name = centered(avatar.bottom() + px(12), card.width - px(34), px(36));
        let answer = centered(name.bottom() + px(19), card.width - px(52), px(49));
        let inset = px(5);
        let submit_side = (answer.height - inset * 2).max(0);
        let submit = Rect::new(
            answer.right() - inset - submit_side,
            answer.y + inset,
            submit_side,
            submit_side,
        );
        let caps = centered(answer.bottom() + px(6), answer.width, px(19));
        let note = centered(caps.bottom(), answer.width, px(38));
        let lane = width / 3;
        let margin = px(20).min(lane / 4);
        let gap = px(7).min(lane / 10);
        let power_side = px(40).min((lane - margin - 2 * gap) / 3);
        let step = power_side + gap;
        let power = Rect::new(
            width - margin - power_side,
            height - margin - power_side,
            power_side,
            power_side,
        );
        let reboot = power.offset(-step, 0);

        let suspend = if sleep {
            reboot.offset(-step, 0)
        } else {
            Rect::default()
        };
        let session = Rect::new(margin, power.y, px(145).min(lane - margin), power_side);
        let user = centered(power.y, session.width, power_side);
        let menu = Rect::new(session.x, session.y - px(7), px(210).min(width - margin), 0);

        Self {
            height: unit,
            clock,
            card,
            avatar,
            name,
            menu,
            suspend,
            date,
            user,
            session,
            caps,
            note,
            answer,
            submit,
            reboot,
            power,
        }
    }

    pub(super) fn px(&self, per_thousand: i32) -> i32 {
        (self.height * per_thousand / 1000).max(1)
    }

    pub fn hit(&self, x: i32, y: i32, submit_visible: bool) -> Option<Control> {
        Control::ALL
            .into_iter()
            .find(|&id| (id != Control::Submit || submit_visible) && self.bounds(id).contains(x, y))
    }

    pub fn session_at(&self, x: i32, y: i32, cursor: usize, count: usize) -> Option<usize> {
        self.session_rows(cursor, count)
            .find_map(|(index, row)| row.contains(x, y).then_some(index))
    }

    pub(super) fn session_rows(
        &self,
        cursor: usize,
        count: usize,
    ) -> impl Iterator<Item = (usize, Rect)> {
        let row_height = self.px(36).max(22);
        let visible = count
            .min(SESSION_ROWS)
            .min((self.menu.y.max(0) / row_height) as usize);
        let start = cursor.saturating_add(1).saturating_sub(visible);
        let bottom = self.menu.y;
        let menu = self.menu;

        (0..visible).map(move |row| {
            let y = bottom - (visible - row) as i32 * row_height;
            (start + row, Rect::new(menu.x, y, menu.width, row_height))
        })
    }

    pub(super) fn bounds(&self, id: Control) -> Rect {
        match id {
            Control::User => self.user,
            Control::Session => self.session,
            Control::Answer => self.answer,
            Control::Submit => self.submit,
            Control::Reboot => self.reboot,
            Control::PowerOff => self.power,
            Control::Suspend => self.suspend,
        }
    }
}
