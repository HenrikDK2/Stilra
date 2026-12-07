use crate::popup::{Control, Detail};
use stilra_ui::interact::Change;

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
#[path = "drawer/slider_keys.rs"]
mod slider_keys;
#[path = "drawer/tiles.rs"]
mod tiles;

pub use card::{Card, CardHit, has_switch, level_icon, level_mute, level_track};
pub use expand::Expand;
pub use header::Header;
pub use layout::{EMPTY_HEIGHT, Layout, Opened, has_chevron, is_split};

pub use slider_keys::SliderKey;

pub use tiles::{SLIDERS, Tiles};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Dashboard,
    Section(Control),
}

pub enum Command {
    Session(stilra_panel_protocol::panel::wm_panel_v1::SessionAction),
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

/// What a dashboard row showed when it was last painted.
#[derive(Default)]
pub struct Value {
    indicator: Option<crate::providers::Indicator>,
    subtitle: String,
    active: bool,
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
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub index: usize,
    pub zone: Zone,
}

/// Dashboard rows in visual order: sliders, toggle tiles, media, notifications.
pub const CONTROLS: [Control; 10] = [
    Control::Volume,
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

pub fn indicator(
    services: &crate::services::Services,
    indicators: &[Option<crate::providers::Indicator>],
    control: Control,
) -> Option<crate::providers::Indicator> {
    if control == Control::Brightness
        && let Some(level) = services.output_brightness()
    {
        return Some(crate::providers::Indicator {
            icon: stilra_raster::IconKind::Brightness,
            available: true,
            badge: None,
            percent: Some(level.into()),
        });
    }

    indicators
        .iter()
        .flatten()
        .copied()
        .find(|item| Control::from_icon(item.icon) == Some(control))
}

pub fn fallback_icon(control: Control) -> stilra_raster::IconKind {
    use stilra_raster::IconKind;

    match control {
        Control::Wifi => IconKind::WifiOff,
        Control::Ethernet => IconKind::EthernetOff,
        Control::Vpn => IconKind::Vpn,
        Control::Bluetooth => IconKind::Bluetooth,
        Control::Dnd => IconKind::DoNotDisturb,
        Control::NightLight => IconKind::Moon,
        Control::Volume => IconKind::VolumeMute,
        Control::Brightness => IconKind::Brightness,
        Control::Media => IconKind::Play,
        Control::Notifications => IconKind::Bell,
        Control::Battery => IconKind::Gear,
    }
}

impl crate::Screen {
    pub fn update_controls(
        &mut self,
        services: &crate::services::Services,
        indicators: &[Option<crate::providers::Indicator>; 10],
    ) {
        if self.rail.is_none() {
            return;
        }

        self.set_tiles(Tiles::from_services(services, indicators));

        let battery = services
            .system
            .battery()
            .map(|battery| (battery.percent.round() as u8, battery.charging));

        self.set_header(battery);

        let Some(rail) = &self.rail else { return };

        if self.drawer.is_none() {
            return;
        }

        for (index, control) in CONTROLS.into_iter().enumerate() {
            let indicator = indicator(services, indicators, control);
            let subtitle = control.subtitle(services);
            let active = control.active(services);
            let old = &mut self.control_values[index];

            if old.indicator != indicator || old.subtitle != subtitle || old.active != active {
                old.indicator = indicator;
                old.subtitle.clear();
                old.subtitle.push_str(&subtitle);
                old.active = active;
                self.dirty[rail.widgets.len() + 4 + index] = true;
            }
        }
    }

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
            None | Some(Zone::Body) if control == Control::Media => {
                self.commands.push(Command::FocusPlayer);
            }
            Some(Zone::Track(percent)) => {
                self.slider_drag = Some((index, percent));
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
                    | Control::Vpn
            ) =>
            {
                self.commands.push(Command::Activate(control));
            }

            _ if has_chevron(control) => self.drawer_detail(index),
            _ => {}
        }
    }

    /// Pointer moved over drawer control `index`.
    pub fn hover_drawer(&mut self, index: Option<usize>) {
        let change = self.drawer_pointer.hover(index);

        self.mark_drawer(change);
    }

    /// Repaints the drawer controls a hover or focus move touched.
    pub fn mark_drawer(&mut self, change: Option<Change>) {
        let Some(rail) = &self.rail else { return };

        for index in change.into_iter().flat_map(Change::ids) {
            let slot = if index < CONTROLS.len() { 4 + index } else { 2 };
            self.dirty[rail.widgets.len() + slot] = true;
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
        self.answer_pairing(false);
        self.detail = (self.detail != Some(detail)).then_some(detail);

        if self.detail.is_some() {
            self.options.keyboard = false;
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

        Some(Card::new(layout.detail, &self.options))
    }

    /// Keeps the header battery pill current: a new level repaints the header, a battery
    /// that comes or goes repaints the whole dashboard because rows move.
    fn set_header(&mut self, battery: Option<(u8, bool)>) {
        if self.battery == battery {
            return;
        }

        let moved = self.resource_usage().is_none() && self.battery.is_some() != battery.is_some();
        self.battery = battery;

        if battery.is_none() && self.drawer == Some(View::Section(Control::Battery)) {
            self.close_drawer();
            return;
        }

        let Some(rail) = &self.rail else { return };

        if moved {
            self.dirty[0] = true;
        } else {
            self.dirty[rail.widgets.len() + 2] = true;
        }
    }
}
