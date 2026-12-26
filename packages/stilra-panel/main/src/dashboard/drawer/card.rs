//! Geometry of the detail card that opens under a dashboard row.

use crate::dashboard::details::{Action, Kind, LevelTarget, Options, Prompt, Row, notices};
use crate::dashboard::popup::Control;
use stilra_ui::{Rect, widgets::DialogActions};

pub(crate) use stilra_ui::widgets::ServiceCard;
mod rows;
use rows::row_height;
pub use rows::{Overflow, row_tops};
mod history;
mod presence;
mod window;
pub use history::History;
pub use presence::Presence;
use window::window;

/// Password or reply field under the selected row.
const ENTRY: i32 = 40;
const FOOTER: i32 = 40;
/// Line shown when the list is empty.
const EMPTY: i32 = 36;
const AUDIO_HEADER: i32 = 52;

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
                .window((ServiceCard(rect).viewport().height - footer).max(0))
        } else {
            let available = if options.control == Some(Control::Volume) {
                (rect.height - AUDIO_HEADER - ServiceCard::BOTTOM).max(0)
            } else {
                ServiceCard(rect).viewport().height
            };

            let limit = rows::list_limit(options) + if entry { ENTRY } else { 0 };
            let (first, end) = window(options, limit.min(available));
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
        let entry = if options.reply.is_some() { ENTRY } else { 0 };
        let limit = rows::list_limit(options);
        if options.control == Some(Control::Notifications) && !options.rows.is_empty() {
            let footer = if notices::has_clear_all(options) {
                FOOTER
            } else {
                0
            };

            return ServiceCard::height((options.history.total() + footer).min(limit + entry));
        }

        if options.control == Some(Control::Volume) {
            // Both tabs share one height; lists scroll inside it.
            return AUDIO_HEADER + limit + entry + ServiceCard::BOTTOM;
        }

        let (first, end) = window(options, limit + entry);
        let list = if options.rows.is_empty() {
            EMPTY
        } else if end - first < rows::list_len(options) {
            limit
        } else {
            (first..end).map(|index| row_height(options, index)).sum()
        };
        ServiceCard::height(list + entry)
    }

    fn footer_height(&self) -> i32 {
        if self.clear_all { FOOTER } else { 0 }
    }

    pub fn list_viewport(&self) -> Rect {
        let mut area = self.rect;
        area.height -= self.footer_height();
        if self.control == Some(Control::Volume) {
            area.y += AUDIO_HEADER;
            area.height = (area.height - AUDIO_HEADER - ServiceCard::BOTTOM).max(0);
            area
        } else {
            ServiceCard(area).viewport()
        }
    }

    pub fn clear_all(&self) -> Option<Rect> {
        const WIDTH: i32 = 88;
        let y = self.rect.bottom() - ServiceCard::BOTTOM - 32;
        (self.clear_all && y >= self.rect.y + ServiceCard::HEADER)
            .then(|| Rect::new(self.rect.right() - notices::INSET - WIDTH, y, WIDTH, 32))
    }

    pub fn switch(&self) -> Rect {
        ServiceCard(self.rect).switch()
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
        let area = self.list_viewport();
        if self.control == Some(Control::Volume) {
            return self.inset(area.y + (area.height - EMPTY).max(0) / 2, EMPTY);
        }
        self.inset(area.y, EMPTY)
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

        if options.rows[index].kind == Kind::Property
            && !options.properties.contains(index, rect, x, y)
        {
            return None;
        }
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
