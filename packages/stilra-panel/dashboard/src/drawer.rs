use crate::Control;
use stilra_ui::interact::{Focus, PointerFeedback, PointerHit, ResizeCursor};

pub mod card;
mod expand;
pub mod header;
pub mod layout;
pub mod media;
mod slider_keys;
mod status;
pub mod tiles;

pub use card::ServiceCard;
pub use card::{
    Card, CardHit, History, Overflow, Presence, entry_buttons, level_mute, level_track, row_tops,
    trust,
};

pub use expand::motion_time;
pub use expand::{Expand, POPOVER_GAP, POPOVER_RADIUS, POPOVER_SHADOW, animated};
pub use header::Header;
pub use layout::{CONTENT_WIDTH, DASHBOARD_SURFACE, GLASS_WIDTH, PAD, SECTION_SURFACE};
pub use layout::{EMPTY_HEIGHT, Layout, Opened, has_chevron, is_split, section_level_track};

pub use media::{BUTTONS, Media, MediaFocus, MediaState};
pub use slider_keys::{STEP_PERCENT, SliderKey};
pub use status::{fallback_icon, indicator};

pub use tiles::{SLIDERS, Tiles, Value};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Dashboard,
    Section(Control),
}

pub enum Command {
    Session(stilra_wlclient::panel_protocol::panel::wm_panel_v1::SessionAction),
    Choose(crate::details::Action),
    Reply(u32, String),
    /// Connect to a secured Wi-Fi access point with this password.
    Connect(String, String),
    Pairing(u32, Option<String>),
    Activate(Control),
    Level(Control, u8),
    AdjustSlider(Control, SliderKey),
    /// Right click on a rail icon.
    Secondary(Control),
    /// Scroll over a slider: one step up (1) or down (-1).
    Step(Control, i8),
    /// Volume of a source or playback stream, in percent.
    CardLevel(crate::details::LevelTarget, u8),
    /// Mute or unmute a source or playback stream.
    CardMute(crate::details::LevelTarget, bool),
    /// Media card button.
    Transport(panel_media::Transport),
    FocusPlayer,
}

impl Command {
    pub fn operation(&self) -> &'static str {
        match self {
            Self::Session(_) => "session",
            Self::Choose(_) => "device-action",
            Self::Reply(..) => "reply",
            Self::Connect(..) => "connect-wifi",
            Self::Pairing(..) => "pair-device",
            Self::Activate(_) => "activate-control",
            Self::Level(..) | Self::AdjustSlider(..) => "set-level",
            Self::Secondary(_) => "secondary-control",
            Self::Step(..) => "adjust-level",
            Self::CardLevel(..) => "set-device-level",
            Self::CardMute(..) => "mute-device",
            Self::Transport(_) => "media-transport",
            Self::FocusPlayer => "focus-media-player",
        }
    }
}

/// Pointer and keyboard state of the open drawer; a drawer starts without any.
#[derive(Default)]
pub struct Input {
    /// Dashboard control under the pointer.
    pub hit: Option<Hit>,
    pub pointer: PointerFeedback<Hit>,
    pub focus: Focus,
    /// Slider row held by the pointer, and the last level sent while dragging it.
    pub slider_drag: Option<(usize, u8)>,
    /// Part of the open detail card under the pointer.
    pub card_hit: Option<CardHit>,
    pub card_pointer: PointerFeedback<CardHit>,
    pub card_drag: Option<(usize, crate::details::LevelTarget, u8)>,
}

/// Part of a dashboard row under the pointer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Zone {
    /// Anywhere on a tile or row that is not one of the parts below.
    Body,
    /// The leading icon of a slider row.
    Icon,
    /// The slider track, with the level under the pointer.
    Track(u8),
    /// The right end that opens the detail card.
    Chevron,
    /// A transport button of the media card.
    Transport(panel_media::Transport),
    /// Absolute position in microseconds on the current seekable track.
    Seek(i64),
    Progress,
    /// The playback title.
    MediaName,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub index: usize,
    pub zone: Zone,
}

impl Hit {
    pub fn pointer_hit(self) -> PointerHit<Self> {
        match self.zone {
            Zone::Progress => PointerHit::None,
            Zone::Track(_) | Zone::Seek(_) => PointerHit::Resize(ResizeCursor::Horizontal),
            Zone::Icon if CONTROLS[self.index] == Control::Brightness => PointerHit::None,
            Zone::MediaName => PointerHit::Action(Self {
                zone: Zone::Body,
                ..self
            }),
            _ => PointerHit::Action(self),
        }
    }
}

/// Dashboard rows in visual order: sliders, toggle tiles, media, notifications.
pub const CONTROLS: [Control; 11] = [
    Control::Volume,
    Control::Microphone,
    Control::Brightness,
    Control::Wifi,
    Control::Ethernet,
    Control::Vpn,
    Control::Bluetooth,
    Control::Dnd,
    Control::NightLight,
    Control::Media,
    Control::Notifications,
];

pub fn slot_of(control: Control) -> Option<usize> {
    CONTROLS.iter().position(|item| *item == control)
}
