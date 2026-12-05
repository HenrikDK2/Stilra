use crate::popup::Control;
use stilra_ui::interact::Change;

mod layout;
mod tiles;

pub use layout::{EMPTY_HEIGHT, Layout, has_chevron, media_buttons, slider_track};
pub use tiles::{SLIDERS, Tiles};

pub enum Command {
    Choose(crate::details::Action),
    Reply(u32, String),
    /// Connect to a secured Wi-Fi access point with this password.
    Connect(String, String),
    Activate(Control),
    Level(Control, u8),
    /// Right click on a rail icon.
    Secondary(Control),
    /// Scroll over a slider: one step up (1) or down (-1).
    Step(Control, i8),
    /// Ask NetworkManager to rescan access points (the Wi-Fi detail opened).
    Scan,
    /// Media card button.
    Transport(panel_media::Transport),
}

#[derive(Default)]
pub struct Value {
    indicator: Option<crate::providers::Indicator>,
    description: String,
    body: String,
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
    /// The right edge that opens the detail view.
    Chevron,
    /// A transport button of the media card.
    Transport(panel_media::Transport),
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub index: usize,
    pub zone: Zone,
}

pub const CONTROLS: [Control; 10] = [
    Control::Wifi,
    Control::Ethernet,
    Control::Vpn,
    Control::Bluetooth,
    Control::Dnd,
    Control::NightLight,
    Control::Brightness,
    Control::Volume,
    Control::Media,
    Control::Notifications,
];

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

        self.set_tiles(Tiles::from_indicators(indicators));

        let Some(rail) = &self.rail else { return };

        if self.drawer.is_none() {
            return;
        }

        for (index, control) in CONTROLS.into_iter().enumerate() {
            let indicator = indicators
                .iter()
                .flatten()
                .copied()
                .find(|item| Control::from_icon(item.icon) == Some(control));
            let (_, description) = control.description(services);
            let old = &mut self.control_values[index];

            let entry = if control == Control::Notifications {
                services
                    .media
                    .notifications()
                    .history()
                    .iter()
                    .find(|entry| entry.open)
            } else {
                None
            };
            let body = entry.map_or("", |entry| entry.body.as_str());

            if old.indicator != indicator || old.description != description || old.body != body {
                old.indicator = indicator;
                old.description.clear();
                old.description.push_str(description);
                old.body.clear();
                old.body.push_str(body);
                self.dirty[rail.widgets.len() + 4 + index] = true;

                if self.detail == Some(crate::popup::Detail::Status(control)) {
                    self.dirty[rail.widgets.len() + 3] = true;
                }
            }
        }
    }

    /// Acts on a click in `zone` of control `index`; `None` is the keyboard.
    pub fn activate_control(&mut self, index: usize, zone: Option<Zone>) {
        let control = CONTROLS[index];

        match zone {
            Some(Zone::Chevron) => self.drawer_detail(index),
            Some(Zone::Transport(button)) => self.commands.push(Command::Transport(button)),
            Some(Zone::Track(percent)) => {
                self.slider_drag = Some((index, percent));
                self.commands.push(Command::Level(control, percent));
            }
            Some(Zone::Icon) if control == Control::Brightness => {}
            _ if matches!(
                control,
                Control::Wifi | Control::Dnd | Control::Bluetooth | Control::Volume
            ) =>
            {
                self.commands.push(Command::Activate(control));
            }

            _ => self.drawer_detail(index),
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
            self.dirty[rail.widgets.len() + 4 + index] = true;
        }
    }

    pub fn drawer_detail(&mut self, index: usize) {
        let detail = crate::popup::Detail::Status(CONTROLS[index]);
        self.detail = (self.detail != Some(detail)).then_some(detail);

        if let Some(rail) = &self.rail {
            self.dirty[rail.widgets.len() + 3] = true;
            self.dirty[rail.widgets.len() + 4 + index] = true;
        }
    }

    /// True on outputs too narrow for detail popups: details expand inside the dashboard.
    fn narrow(&self) -> bool {
        self.output_width / self.scale < 734
    }

    pub fn inline_detail(&self) -> bool {
        self.drawer.is_some()
            && self.narrow()
            && matches!(self.detail, Some(crate::popup::Detail::Status(_)))
    }

    /// Dashboard geometry for the current output. The glass grows only while an inline
    /// detail is open.
    pub fn drawer_layout(&self) -> Layout {
        Layout::new(self.logical.1 as i32, &self.tiles, self.inline_detail())
    }
}
