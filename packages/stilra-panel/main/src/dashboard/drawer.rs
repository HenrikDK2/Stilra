use crate::popup::{Control, Detail};
use stilra_ui::interact::{Focus, PointerFeedback, PointerHit, ResizeCursor};

#[path = "drawer/actions.rs"]
mod actions;
#[path = "drawer/card.rs"]
mod card;
#[path = "drawer/expand.rs"]
mod expand;
#[path = "drawer/header.rs"]
mod header;
#[path = "drawer/layout.rs"]
mod layout;
#[path = "drawer/media.rs"]
mod media;
#[path = "drawer/slider_keys.rs"]
mod slider_keys;
#[path = "drawer/status.rs"]
mod status;
#[path = "drawer/tiles.rs"]
mod tiles;

pub(crate) use card::ServiceCard;
pub use card::{
    Card, CardHit, History, Overflow, Presence, entry_buttons, level_mute, level_track, row_tops,
    trust,
};

pub(crate) use expand::motion_time;
pub use expand::{Expand, POPOVER_GAP, POPOVER_RADIUS, POPOVER_SHADOW, animated};
pub use header::Header;
pub(crate) use layout::{CONTENT_WIDTH, DASHBOARD_SURFACE, PAD, SECTION_SURFACE};
pub use layout::{EMPTY_HEIGHT, Layout, Opened, has_chevron, is_split, section_level_track};

pub use media::{BUTTONS, MediaFocus, MediaState};
pub use slider_keys::SliderKey;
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
    pub(crate) fn operation(&self) -> &'static str {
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

impl crate::Screen {
    /// Acts on a click in `zone` of control `index`; `None` is the keyboard.
    pub fn activate_control(&mut self, index: usize, zone: Option<Zone>) {
        if index >= CONTROLS.len() {
            if let Some(action) = self.drawer_actions().action(index) {
                self.commands.push(Command::Session(action));
                self.close_drawer();
            }

            return;
        }

        let control = CONTROLS[index];

        match zone {
            Some(Zone::Chevron) => self.drawer_detail(index),
            Some(Zone::Transport(button)) => self.commands.push(Command::Transport(button)),
            Some(Zone::Seek(at)) => {
                self.playback.drag = Some(at);
                self.damage_media();
            }
            None if control == Control::Media && self.playback.focus != MediaFocus::Title => {
                if let MediaFocus::Button(i) = self.playback.focus {
                    self.commands.push(Command::Transport(BUTTONS[i]));
                }
            }
            None | Some(Zone::Body) if control == Control::Media => {
                self.commands.push(Command::FocusPlayer);
            }
            Some(Zone::Track(percent)) => {
                self.drawer_input.slider_drag = Some((index, percent));
                self.commands.push(Command::Level(control, percent));
            }
            Some(Zone::Icon) if control == Control::Brightness => {}
            _ if matches!(
                control,
                Control::Wifi
                    | Control::Ethernet
                    | Control::Dnd
                    | Control::NightLight
                    | Control::Bluetooth
                    | Control::Volume
                    | Control::Microphone
                    | Control::Vpn
            ) =>
            {
                self.commands.push(Command::Activate(control));
            }

            _ if has_chevron(control) => self.drawer_detail(index),
            _ => {}
        }
    }

    /// Opens the detail card under control `index`, or closes it when it is open. One
    /// card at a time: opening another closes the current one.
    pub fn drawer_detail(&mut self, index: usize) {
        let Some(&control) = CONTROLS.get(index) else {
            return;
        };

        if !has_chevron(control) {
            return;
        }

        let detail = Detail::Status(control);

        // Sound has no compact form: its section always shows the full card.
        if self.drawer == Some(View::Section(Control::Volume)) && self.detail == Some(detail) {
            return;
        }

        self.answer_pairing(false);
        self.detail = (self.detail != Some(detail)).then_some(detail);

        if self.detail.is_some() {
            self.options.focus = crate::details::CardFocus::None;
        }

        if let Some(rail) = &self.rail {
            self.dirty[rail.widgets.len() + 4 + index] = true;
        }
    }

    /// The card that should show: slot of the open control and its full height.
    pub fn wanted_card(&self) -> Option<(usize, i32)> {
        self.drawer?;

        let Some(Detail::Status(control)) = self.detail else {
            return None;
        };

        let slot = slot_of(control).filter(|slot| self.drawer_tiles().shown(*slot))?;

        Some((slot, Card::height(&self.options)))
    }

    /// Finds the header button or row under the pointer.
    pub fn drawer_hit(&self, x: i32, y: i32) -> Option<Hit> {
        self.drawer?;
        let layout = self.drawer_layout();

        if self.section_closing || !layout.glass.contains(x, y) {
            return None;
        }

        if let Some((index, _)) = self
            .drawer_actions()
            .buttons(layout.header)
            .find(|(_, button)| button.bounds().contains(x, y))
        {
            return Some(Hit {
                index,
                zone: Zone::Body,
            });
        }

        let index = layout.hit(x, y)?;

        Some(Hit {
            index,
            zone: layout.zone(index, x, y),
        })
    }

    /// Dashboard geometry for the current output and card animation.
    pub fn drawer_layout(&self) -> Layout {
        let mut layout = self.full_drawer_layout();

        layout.glass = self.section_motion.revealed(layout.glass, layout.origin_y);

        layout
    }

    pub fn full_drawer_layout(&self) -> Layout {
        if let Some(View::Section(control)) = self.drawer {
            let anchor = self.rail.as_ref().and_then(|rail| {
                rail.widgets.iter().find(|widget| {
                    matches!(widget.kind, crate::widgets::Kind::Status(item)
                        if Control::from_icon(item.icon) == Some(control))
                })
            });

            let detail = self
                .wanted_card()
                .map_or(0, |(slot, height)| self.expand.laid_out(slot, height));
            return Layout::section(
                self.logical.1 as i32,
                anchor.map_or(Default::default(), |widget| widget.rect),
                control,
                self.drawer_tiles(),
                (detail, self.options.audio_device_height),
            );
        }

        let opened = self.expand.slot.map(|slot| Opened {
            slot,
            height: self.expand.height,
            full_height: self.expand.full_height,
        });

        Layout::new(
            self.logical.1 as i32,
            &self.drawer_tiles(),
            self.drawer_battery().is_some() || self.resource_usage().is_some(),
            opened,
        )
    }

    /// The open card's geometry, while one shows.
    pub fn drawer_card(&self) -> Option<Card> {
        self.expand.slot?;

        let layout = self.drawer_layout();

        (layout.detail.height > 0).then(|| {
            Card::new(
                layout.detail,
                &self.options,
                matches!(self.drawer, Some(View::Section(_))),
            )
        })
    }
}
