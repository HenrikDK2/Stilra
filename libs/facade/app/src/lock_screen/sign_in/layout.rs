use crate::Size;
use stilra_ui::{Rect, widgets::Secret};

const SESSION_ROWS: usize = 6;

/// Controls shared by painting and hit testing.
///
/// ```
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
/// let answer = Answer::Secret { dots: 3, caps: false };
/// ```
pub enum Answer<'a> {
    Secret { dots: usize, caps: bool },
    Visible(&'a Secret),
    Hidden,
}

/// A sign-in frame and its hit test share the same control bounds.
///
/// ```
/// use stilra_app::{Size, lock_screen::sign_in::Layout};
/// assert!(Layout::new(Size::new(800, 600)).hit(0, 0).is_none());
/// ```
pub struct Layout {
    pub(super) clock: Rect,
    pub(super) avatar: Rect,
    pub(super) name: Rect,
    pub(super) card: Rect,
    menu: Rect,
    suspend: Rect,
    pub(super) date: Rect,
    user: Rect,
    pub(super) session: Rect,
    pub(super) note: Rect,
    pub(super) answer: Rect,
    pub(super) submit: Rect,
    reboot: Rect,
    power: Rect,
}

impl Layout {
    pub fn new(size: Size) -> Self {
        let width = size.width as i32;
        let height = size.height as i32;
        let panel_width = (width - 32).clamp(96, 352);
        let x = (width - panel_width) / 2;
        let clock = Rect::new(0, (height / 10).min((height - 420).max(0)), width, 100);
        let date = Rect::new(0, clock.bottom(), width, 30);
        let top = (height / 2 - 48).max(date.bottom() + 16);
        let card = Rect::new(x, top, panel_width, 224);
        let avatar = card.place(68, 68, 0.5, 0.0).offset(0, 20);
        let name = Rect::new(x + 50, avatar.bottom() + 10, panel_width - 100, 30);
        let user = Rect::new(name.right() + 4, name.y, 30, 30);
        let answer = Rect::new(x + 20, name.bottom() + 12, panel_width - 40, 46);
        let submit = Rect::new(answer.right() - 41, answer.y + 5, 36, 36);
        let note = Rect::new(answer.x, answer.bottom() + 6, answer.width, 48);
        let session = Rect::new(
            20,
            height - 58,
            width.saturating_sub(188).clamp(24, 164),
            38,
        );
        let menu = Rect::new(session.x, session.y - 8, (width - 40).clamp(24, 230), 0);
        let power = Rect::new(width - 58, session.y, 38, 38);
        let reboot = power.offset(-46, 0);
        let suspend = reboot.offset(-46, 0);

        Self {
            clock,
            avatar,
            name,
            card,
            menu,
            suspend,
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

    pub fn session_at(&self, x: i32, y: i32, cursor: usize, count: usize) -> Option<usize> {
        self.session_rows(cursor, count)
            .find_map(|(index, row)| row.contains(x, y).then_some(index))
    }

    pub(super) fn session_rows(
        &self,
        cursor: usize,
        count: usize,
    ) -> impl Iterator<Item = (usize, Rect)> {
        let row_height = 34;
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
