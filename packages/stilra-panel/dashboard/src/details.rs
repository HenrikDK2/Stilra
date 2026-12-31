pub mod departures;
pub mod notices;
pub mod rows;
pub mod slide;

use crate::Control;
use panel_system::bluetooth::{DeviceAction, PairingPrompt};
use stilra_raster::IconKind;

/// What the open text entry of a detail list is for.
#[derive(Clone, PartialEq)]
pub enum Prompt {
    /// Inline reply to notification `id`.
    Reply(u32),
    /// Password for the Wi-Fi access point at this path.
    Password(String),
    Bluetooth(u32, PairingPrompt),
}

#[derive(Clone, PartialEq)]
pub enum Action {
    Output(String),
    Input(String),
    Discovery(bool),
    Bluetooth(String, DeviceAction),
    Network(String),
    Vpn(String),
    Dismiss(u32),
    Reply(u32),
    /// A secured Wi-Fi network without a saved profile: asks for its password.
    Secure(String),
    Notify(u32, String),
    /// Mark every open notification read.
    ClearAll,
}

/// How a detail list row looks and whether the keyboard can select it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Selectable entry: a network, device, output or action.
    Item,
    /// Small heading between groups.
    Section,
    /// Plain information line.
    Text,
    /// A read-only property with a copyable value.
    Property,
    /// Volume of an output, input or application: level in percent and mute state.
    Level(LevelTarget, u8, bool),
    /// Top of a notification entry: image, application and summary. `height` covers the
    /// whole entry card through its body lines and buttons.
    Notice { id: u32, height: i16, has_art: bool },
    /// One wrapped body line of the notification entry above.
    Line,
    /// Mark read button at the top right of the notification entry above.
    Close,
    /// Action button of the entry above: offset from the text column, width, and whether
    /// it starts the button line.
    Button { x: i16, width: i16, first: bool },
    /// Space that closes a notification entry.
    Gap,
}

/// Pulse indices are scoped to their object type.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum LevelTarget {
    /// Row of the application list, playing or silent.
    App(u32),
    Input(u32),
    Output,
}

#[derive(Clone, PartialEq)]
pub struct Row {
    pub label: String,
    pub action: Option<Action>,
    /// Connected, default or current: painted with a check mark.
    pub active: bool,
    pub kind: Kind,
    pub icon: Option<IconKind>,
    /// Painted with a lock at the right end.
    pub secured: bool,
    /// An application that does not play now: painted dimmed.
    pub quiet: bool,
    /// Supporting text aligned to the trailing edge.
    pub note: std::borrow::Cow<'static, str>,
}

impl Row {
    pub fn selectable(&self) -> bool {
        self.action.is_some() || matches!(self.kind, Kind::Level(..) | Kind::Property)
    }
}

#[derive(Default)]
pub enum AudioPage {
    #[default]
    Devices,
    Applications,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum CardFocus {
    #[default]
    None,
    Row,
    Switch,
    AudioTab,
}

#[derive(Default)]
pub struct Options {
    pub properties: crate::property::Properties,
    pub control: Option<Control>,
    pub refresh_rows: bool,
    pub refresh_art: bool,
    pub rows: Vec<Row>,
    pub selected: usize,
    /// Text entry open in the list, and what it is for.
    pub reply: Option<(
        Prompt,
        stilra_ui::TextEdit<stilra_app::text_field::Credential>,
    )>,
    pub reply_focused: bool,
    pub focus: CardFocus,
    /// Height of the Devices card most recently shown in this Sound popover.
    pub audio_device_height: i32,
    pub audio: AudioPage,
    pub next_audio: Option<AudioPage>,
    /// Rows that changed place and still glide to it.
    pub slide: slide::Slide,
    /// First row shown after wheel scrolling; `None` follows the selection.
    pub scroll: Option<usize>,
    pub history: crate::drawer::History,
}

impl Options {
    /// The selected row's place in new `rows`: the selection follows its row when the list
    /// reorders, for example after a scan. An unfocused history has no selection to
    /// preserve. Otherwise an arrival while opening can scroll the newest card out of view.
    pub fn selected_in(&self, control: Option<Control>, rows: &[Row]) -> Option<usize> {
        let old = self.rows.get(self.selected).filter(|_| {
            control != Some(Control::Notifications)
                || self.focus == CardFocus::Row
                || self.reply.is_some()
                || self.scroll.is_some()
        })?;

        rows.iter().position(|row| {
            row.selectable()
                && row.label == old.label
                && row.action == old.action
                && match (row.kind, old.kind) {
                    (Kind::Level(target, ..), Kind::Level(previous, ..)) => target == previous,
                    _ => true,
                }
        })
    }

    /// Whether the application list shows, or will with the next paint.
    pub fn lists_applications(&self) -> bool {
        let page = self.next_audio.as_ref().unwrap_or(&self.audio);
        self.control == Some(Control::Volume) && matches!(page, AudioPage::Applications)
    }

    pub fn applications(&self) -> bool {
        matches!(self.audio, AudioPage::Applications)
    }

    /// Next selectable row after `from` (or before it when `forward` is false), staying
    /// put at either end.
    pub fn step(&self, from: usize, forward: bool) -> usize {
        let found = if forward {
            (from + 1..self.rows.len()).find(|&index| self.rows[index].selectable())
        } else {
            (0..from).rev().find(|&index| self.rows[index].selectable())
        };

        found.unwrap_or(from)
    }

    /// The first selectable row, or 0.
    pub fn first_selectable(&self) -> usize {
        self.rows.iter().position(Row::selectable).unwrap_or(0)
    }
}
