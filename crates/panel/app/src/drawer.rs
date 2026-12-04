use crate::{popup::Control, widgets::Rect};
use panel_protocol::panel::wm_panel_v1::Origin;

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
}

pub const CONTROLS: [Control; 9] = [
    Control::Wifi,
    Control::Ethernet,
    Control::Vpn,
    Control::Bluetooth,
    Control::Brightness,
    Control::Volume,
    Control::Media,
    Control::Notifications,
    Control::Battery,
];

pub fn fallback_icon(control: Control) -> shared_raster::IconKind {
    use shared_raster::IconKind;

    match control {
        Control::Wifi => IconKind::WifiOff,
        Control::Ethernet => IconKind::EthernetOff,
        Control::Vpn => IconKind::Vpn,
        Control::Bluetooth => IconKind::Bluetooth,
        Control::Volume => IconKind::VolumeMute,
        Control::Brightness => IconKind::Brightness,
        Control::Media => IconKind::Play,
        Control::Notifications => IconKind::Bell,
        Control::Battery => IconKind::Gear,
    }
}

/// Logical coordinates relative to the parent layer surface.
#[derive(Clone, Copy)]
pub struct Layout {
    pub glass: Rect,
    pub calendar: Rect,
    pub header: Rect,
    pub controls: [Rect; 9],
}

impl Layout {
    pub fn new(height: i32, origin: Origin) -> Self {
        let expanded = origin == Origin::Clock;
        let calendar_height = if expanded { 222 } else { 82 };
        let quick_height = if expanded { 44 } else { 100 };
        let height_needed = 28 + 66 + calendar_height + quick_height + 2 * 36 + 3 * 44 + 48;
        let glass = Rect::new(
            80,
            (height - height_needed).max(0),
            332,
            height_needed.min(height),
        );
        let section = |x, top: i32, width, row_height: i32| {
            let y = |offset: i32| glass.y + offset * glass.h / height_needed;
            Rect::new(x, y(top), width, y(top + row_height) - y(top))
        };

        let header = section(94, 14, 304, 60);
        let calendar = section(94, 80, 304, calendar_height);
        let start = 88 + calendar_height;
        let controls = std::array::from_fn(|i| {
            let index = i as i32;

            match i {
                0..4 if expanded => section(94 + index * 78, start, 70, 38),
                0..4 => section(94 + index % 2 * 156, start + index / 2 * 50, 148, 44),
                4..6 => section(94, start + quick_height + (index - 4) * 36, 304, 32),
                _ => section(94, start + quick_height + 76 + (index - 6) * 44, 304, 38),
            }
        });

        Self {
            glass,
            calendar,
            header,
            controls,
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

            if old.indicator != indicator || old.description != description {
                old.indicator = indicator;
                old.description.clear();
                old.description.push_str(description);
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
            Control::Wifi
                | Control::Bluetooth
                | Control::Media
                | Control::Volume
                | Control::Notifications
        ) {
            self.commands.push(Command::Activate(control));
        } else {
            self.drawer_detail(index);
        }
    }

    pub fn drawer_interaction(&mut self, focus: bool, next: Option<usize>) {
        let field = if focus {
            &mut self.drawer_focus
        } else {
            &mut self.drawer_hover
        };

        if *field == next {
            return;
        }

        if let Some(rail) = &self.rail {
            for index in [*field, next].into_iter().flatten() {
                self.dirty[rail.widgets.len() + 4 + index] = true;
            }
        }

        *field = next;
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
