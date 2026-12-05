use crate::popup::Control;
use stilra_panel_protocol::panel::wm_panel_v1::Origin;
use stilra_ui::{Rect, interact::Change};

mod tiles;

pub use tiles::Tiles;
use tiles::{MEDIA, NOTIFICATIONS, SLIDERS, SYSTEM, TOGGLES};

/// Slots packed together with `slot`: the toggle grid, the slider rows, or alone.
fn group_of(slot: usize) -> std::ops::Range<usize> {
    match slot {
        0..6 => TOGGLES,
        6..8 => SLIDERS,
        _ => slot..slot + 1,
    }
}

pub enum Command {
    Choose(crate::details::Action),
    Reply(u32, String),
    Activate(Control),
    Level(Control, u8),
}

#[derive(Default)]
pub struct Value {
    indicator: Option<crate::providers::Indicator>,
    description: String,
    body: String,
    pub reply_id: Option<u32>,
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub index: usize,
    pub percent: i32,
    pub notification_button: Option<usize>,
}

pub fn notification_buttons(card: Rect) -> [Rect; 2] {
    let height = (card.height / 4).min(26);
    std::array::from_fn(|i| {
        Rect::new(
            card.x + 14 + i as i32 * 94,
            card.y + card.height - height - 4,
            88,
            height,
        )
    })
}

pub const CONTROLS: [Control; 11] = [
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
    Control::System,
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
        Control::Battery | Control::System => IconKind::Gear,
    }
}

/// Logical coordinates relative to the parent layer surface.
#[derive(Clone, Copy)]
pub struct Layout {
    pub glass: Rect,
    pub calendar: Rect,
    pub header: Rect,
    pub controls: [Rect; CONTROLS.len()],
    pub tiles: Tiles,
}

impl Layout {
    pub fn new(height: i32, origin: Origin, tiles: &Tiles) -> Self {
        let expanded = origin == Origin::Clock;
        let calendar_height = if expanded { 222 } else { 82 };

        let quick_height = match (expanded, tiles.count(TOGGLES)) {
            (_, 0) => 0,
            (true, _) => 44,
            (false, count) => count.div_ceil(2) as i32 * 50,
        };

        let notification_height = if expanded { 110 } else { 38 };

        let slider_block = match tiles.count(SLIDERS) {
            0 => 0,
            count => count as i32 * 36 + 4,
        };

        let media_height = if tiles.shown(MEDIA) { 44 } else { 0 };

        let notification_block = if tiles.shown(NOTIFICATIONS) {
            notification_height + 6
        } else {
            0
        };
        let system_height = if tiles.shown(SYSTEM) { 38 } else { 0 };
        let height_needed = 28
            + 66
            + calendar_height
            + quick_height
            + slider_block
            + media_height
            + notification_block
            + system_height
            + 50;
        let glass = Rect::new(
            80,
            (height - height_needed).max(0),
            332,
            height_needed.min(height),
        );
        let section = |x, top: i32, width, row_height: i32| {
            let y = |offset: i32| glass.y + offset * glass.height / height_needed;
            Rect::new(x, y(top), width, y(top + row_height) - y(top))
        };

        let header = section(94, 14, 304, 60);
        let calendar = section(94, 80, 304, calendar_height);
        let start = 88 + calendar_height;
        let rest = start + quick_height;
        let controls = std::array::from_fn(|slot| {
            if !tiles.shown(slot) {
                return Rect::default();
            }

            let rank = tiles.rank(group_of(slot), slot) as i32;

            match slot {
                0..6 if expanded => section(94 + rank * 51, start, 48, 38),
                0..6 => section(94 + rank % 2 * 156, start + rank / 2 * 50, 148, 44),
                6..8 => section(94, rest + rank * 36, 304, 32),
                MEDIA => section(94, rest + slider_block, 304, 38),
                NOTIFICATIONS => section(
                    94,
                    rest + slider_block + media_height,
                    304,
                    notification_height,
                ),
                _ => section(
                    94,
                    rest + slider_block + media_height + notification_block,
                    304,
                    38,
                ),
            }
        });

        Self {
            glass,
            calendar,
            header,
            controls,
            tiles: *tiles,
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.controls.iter().position(|rect| rect.contains(x, y))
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
            let reply_id = entry
                .filter(|entry| {
                    entry
                        .actions
                        .iter()
                        .any(|action| action.key == "inline-reply")
                })
                .map(|entry| entry.id);

            if old.indicator != indicator
                || old.description != description
                || old.body != body
                || old.reply_id != reply_id
            {
                old.reply_id = reply_id;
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

    pub fn activate_control(&mut self, index: usize, fraction: Option<i32>) {
        let control = CONTROLS[index];

        if fraction.is_some_and(|percent| percent >= 84) {
            self.drawer_detail(index);
        } else if matches!(control, Control::Volume | Control::Brightness)
            && let Some(level) = fraction
        {
            self.commands.push(Command::Level(
                control,
                (level * 100 / 84).clamp(0, 100) as u8,
            ));
        } else if matches!(
            control,
            Control::Wifi | Control::Dnd | Control::Bluetooth | Control::Media | Control::Volume
        ) {
            self.commands.push(Command::Activate(control));
        } else {
            self.drawer_detail(index);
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

    pub fn inline_detail(&self) -> bool {
        self.drawer.is_some()
            && self.output_width / self.scale < 734
            && matches!(self.detail, Some(crate::popup::Detail::Status(_)))
    }
}
