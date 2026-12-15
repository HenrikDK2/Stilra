//! Geometry of the detail card that opens under a dashboard row.

use crate::details::{Action, Kind, LevelTarget, Options, Prompt, Row, notices};
use crate::popup::Control;
use stilra_ui::{Rect, widgets::DialogActions};

#[path = "card/rows.rs"]
mod rows;
use rows::row_height;
pub use rows::{Overflow, row_tops};
#[path = "card/history.rs"]
mod history;
#[path = "card/window.rs"]
mod window;
pub use history::History;
use window::window;

/// Card header: round icon, title and the optional switch.
const HEADER: i32 = 56;
const ROW: i32 = 36;
/// Password or reply field under the selected row.
const ENTRY: i32 = 40;
const BOTTOM: i32 = 8;
const FOOTER: i32 = 40;
/// Line shown when the list is empty.
const EMPTY: i32 = 36;
const ICON: i32 = 32;

/// Cards with an on/off switch in their header.
pub fn has_switch(control: Control) -> bool {
    matches!(
        control,
        Control::Wifi | Control::Bluetooth | Control::Notifications
    )
}

pub fn trust(row: &Row) -> bool {
    matches!(
        row.action,
        Some(Action::Bluetooth(
            _,
            panel_system::bluetooth::DeviceAction::Trust(_)
        ))
    )
}

/// Part of the detail card under the pointer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CardHit {
    AudioTab(bool),
    PasswordAnswer(bool),
    /// The header switch.
    Switch,
    /// A list row by index.
    Row(usize),
    PairingAnswer(bool),
    /// The track of an application volume row, with the level under the pointer.
    Level {
        row: usize,
        target: LevelTarget,
        percent: u8,
    },
    /// The mute button of an application volume row, with the state it is in now.
    Mute {
        row: usize,
        target: LevelTarget,
        muted: bool,
    },
}

impl CardHit {
    pub fn pointer_hit(self) -> stilra_ui::interact::PointerHit<Self> {
        use stilra_ui::interact::{PointerHit, ResizeCursor};

        match self {
            Self::Level { .. } => PointerHit::Resize(ResizeCursor::Horizontal),
            _ => PointerHit::Action(self),
        }
    }

    /// The list row this part belongs to.
    pub fn row(self) -> Option<usize> {
        match self {
            Self::Switch | Self::PairingAnswer(_) | Self::AudioTab(_) | Self::PasswordAnswer(_) => {
                None
            }
            Self::Row(row) | Self::Level { row, .. } | Self::Mute { row, .. } => Some(row),
        }
    }
}

/// The card at `rect` for the list in `options`: which rows show and where.
#[derive(Clone, Copy)]
pub struct Card {
    pub rect: Rect,
    shift: i32,
    first: usize,
    end: usize,
    clear_all: bool,
    /// The text entry sits under the selected row.
    entry: bool,
    control: Option<Control>,
    standalone: bool,
}

impl Card {
    pub fn new(rect: Rect, options: &Options, standalone: bool) -> Self {
        let entry = options.reply.is_some();
        let clear_all = notices::has_clear_all(options);
        let (first, end, shift) = if options.control == Some(Control::Notifications) {
            let footer = if clear_all { FOOTER } else { 0 };
            options
                .history
                .window(rect.height - HEADER - BOTTOM - footer)
        } else {
            let (first, end) = window(options, rows::list_limit(options));
            (first, end, 0)
        };

        Self {
            rect,
            shift,
            first,
            end,
            clear_all,
            entry,
            control: options.control,
            standalone,
        }
    }

    /// Full height of the card for `options`.
    pub fn height(options: &Options) -> i32 {
        let card = Self::new(Rect::default(), options, false);
        if options.control == Some(Control::Notifications) && !options.rows.is_empty() {
            let visible = rows::list_limit(options) + if card.entry { ENTRY } else { 0 };
            return HEADER + (options.history.total() + card.footer_height()).min(visible) + BOTTOM;
        }

        // An overflowing list keeps one height while it scrolls.
        let list: i32 = if card.end - card.first < rows::list_len(options) {
            rows::list_limit(options)
        } else {
            (card.first..card.end)
                .map(|index| row_height(options, index))
                .sum::<i32>()
                + card.footer_height()
        };
        let entry = if card.entry { ENTRY } else { 0 };
        let list = if options.rows.is_empty() { EMPTY } else { list };

        card.heading_height() + list + entry + BOTTOM
    }

    fn footer_height(&self) -> i32 {
        if self.clear_all { FOOTER } else { 0 }
    }

    pub fn list_viewport(&self) -> Rect {
        let top = self.rect.y + self.heading_height();
        let bottom = self.rect.bottom() - BOTTOM - self.footer_height();
        Rect::new(self.rect.x, top, self.rect.width, (bottom - top).max(0))
    }

    pub fn clear_all(&self) -> Option<Rect> {
        const WIDTH: i32 = 88;
        let y = self.rect.bottom() - BOTTOM - 32;
        (self.clear_all && y >= self.rect.y + HEADER)
            .then(|| Rect::new(self.rect.right() - notices::INSET - WIDTH, y, WIDTH, 32))
    }

    /// The round icon of the header.
    pub fn icon(&self) -> Rect {
        Rect::new(self.rect.x + 16, self.rect.y + 12, ICON, ICON)
    }

    /// The header title line.
    pub fn title(&self) -> Rect {
        Rect::new(
            self.rect.x + 60,
            self.rect.y + 12,
            self.rect.width - 130,
            ICON,
        )
    }

    /// The header switch; toggles the service.
    pub fn switch(&self) -> Rect {
        Rect::new(
            self.rect.x + self.rect.width - 60,
            self.rect.y + 12,
            44,
            ICON,
        )
    }

    pub fn has_switch(&self) -> bool {
        self.control.is_some_and(|control| {
            has_switch(control)
                || self.standalone && matches!(control, Control::Ethernet | Control::Vpn)
        })
    }

    pub fn audio_tabs(&self) -> [Rect; 2] {
        const GAP: i32 = 8;
        let mut tab = self.inset(self.rect.y + 12, 32);

        if self.standalone {
            tab.x += 12;
            tab.width -= 24;
        }

        tab.width = (tab.width - GAP) / 2;

        [tab, tab.offset(tab.width + GAP, 0)]
    }

    /// The line under the header that says the list is empty.
    pub fn empty(&self) -> Rect {
        self.inset(self.rect.y + self.heading_height(), EMPTY)
    }

    /// The text entry under the selected row while a prompt is open.
    pub fn entry(&self, options: &Options) -> Option<Rect> {
        if !self.entry {
            return None;
        }

        let (_, row) = self
            .rows(options)
            .find(|(index, _)| *index == options.selected)?;

        Some(Rect::new(
            row.x + 8,
            row.y + row.height + 2,
            row.width - 16,
            ENTRY - 6,
        ))
    }

    /// The part of the card under `(x, y)`.
    pub fn hit(&self, options: &Options, x: i32, y: i32) -> Option<CardHit> {
        if matches!(options.reply, Some((Prompt::Password(_), _))) {
            let entry = self.entry(options)?;
            return entry_buttons(entry, true).into_iter().enumerate().find_map(
                |(index, button)| {
                    button
                        .contains(x, y)
                        .then_some(CardHit::PasswordAnswer(index == 1))
                },
            );
        }

        if let Some((Prompt::Bluetooth(_, kind), _)) = &options.reply {
            let entry = self.entry(options).filter(|entry| entry.contains(x, y))?;
            let submit = !matches!(
                kind,
                panel_system::bluetooth::PairingPrompt::DisplayPasskey(_)
            );

            return entry_buttons(entry, submit)
                .into_iter()
                .position(|button| button.contains(x, y))
                .map(|index| CardHit::PairingAnswer(index == 1));
        }

        if self.has_switch() && self.switch().contains(x, y) {
            return Some(CardHit::Switch);
        }

        if self.control == Some(Control::Notifications) {
            if self.clear_all().is_some_and(|button| button.contains(x, y)) {
                return Some(CardHit::Row(options.rows.len() - 1));
            }
            if !self.list_viewport().contains(x, y) {
                return None;
            }
        }

        if self.control == Some(Control::Volume) {
            for (index, rect) in self.audio_tabs().into_iter().enumerate() {
                if rect.contains(x, y) {
                    return Some(CardHit::AudioTab(index == 1));
                }
            }
        }

        if let Some((index, _)) = self
            .rows(options)
            .find(|(index, rect)| trust(&options.rows[*index]) && rect.contains(x, y))
        {
            return Some(CardHit::Row(index));
        }

        // Notification entry cards lie under their buttons, so only selectable rows count.
        let (index, rect) = self
            .rows(options)
            .find(|(index, rect)| options.rows[*index].selectable() && rect.contains(x, y))?;

        let track = level_track(rect);

        match options.rows[index].kind {
            Kind::Level(target, _, muted) if level_mute(rect).contains(x, y) => {
                Some(CardHit::Mute {
                    row: index,
                    target,
                    muted,
                })
            }
            Kind::Level(target, _, _) if x >= track.x - 8 => Some(CardHit::Level {
                row: index,
                target,
                percent: stilra_ui::widgets::Slider::percent_at(track, x),
            }),
            _ => Some(CardHit::Row(index)),
        }
    }

    fn inset(&self, y: i32, height: i32) -> Rect {
        Rect::new(self.rect.x + 6, y, self.rect.width - 12, height)
    }

    fn heading_height(&self) -> i32 {
        if self.control == Some(Control::Volume) {
            52
        } else {
            HEADER
        }
    }
}

/// Track between the audio name and the numeric reading.
pub fn level_track(row: Rect) -> Rect {
    let start = row.width * 56 / 100;
    Rect::new(
        row.x + start,
        row.y + row.height / 2 - 3,
        row.width - start - 53,
        5,
    )
}

/// Mute button at the left end of an audio row.
pub fn level_mute(row: Rect) -> Rect {
    Rect::new(row.x, row.center().1 - 14, 28, 28)
}

/// Cancel and primary buttons trailing in an entry row, at the shared Modal widths.
/// Without a primary the row holds Cancel alone.
pub fn entry_buttons(entry: Rect, submit: bool) -> [Rect; 2] {
    let row = Rect::new(entry.x, entry.y + 3, entry.width - 4, entry.height - 6);

    DialogActions::buttons(row, submit)
}
