use crate::app::sidebar::Sections;
mod events;
#[cfg(test)]
mod raster;
mod rows;

use std::{collections::BTreeMap, path::PathBuf};

use files_ops::devices::{DeviceKind, Drive};
use stilra_app::ui::{
    Brush, IconKind, Rect, Rgba,
    interact::State,
    text::Style,
    widgets::{Button, capacity_bar, capacity_outline},
};

use stilra_sys::fs::Space;
use stilra_udisks::Action;

const DRIVE_HEIGHT: i32 = 60;
const CAPACITY_TEXT: Style = Style::new(12, 400);
const ERROR_HEIGHT: i32 = 44;
const CONTROL_WIDTH: i32 = 24;

#[derive(Default)]
pub(super) struct Devices {
    link: Option<
        stilra_app::system_bus::SystemHandle<'static, super::super::App, stilra_udisks::Client>,
    >,
    changed: bool,
    outcomes: Vec<stilra_udisks::Outcome>,
    mounted: Vec<Drive>,
    request: Option<Request>,
    error: Option<DeviceError>,
    busy_scan: bool,
}

pub(super) enum Request {
    Command(String, Action),
    Terminal(PathBuf),
}

struct DeviceError {
    drive: String,
    text: String,
    terminal: Option<PathBuf>,
}

impl Devices {
    fn error_for(&self, drive: &Drive) -> Option<&DeviceError> {
        self.error
            .as_ref()
            .filter(|error| drive.service.as_ref() == Some(&error.drive))
    }

    pub(super) fn height(&self, drive: &Drive) -> i32 {
        DRIVE_HEIGHT
            + if self.error_for(drive).is_some() {
                ERROR_HEIGHT
            } else {
                0
            }
    }

    pub(super) fn click(
        &self,
        drive: &Drive,
        spaces: &BTreeMap<PathBuf, Space>,
        area: Rect,
        (x, y): (i32, i32),
    ) -> (Option<PathBuf>, Option<Request>) {
        if y >= area.y + DRIVE_HEIGHT {
            if terminal_rect(area).contains(x, y)
                && let Some(path) = self
                    .error_for(drive)
                    .and_then(|error| error.terminal.clone())
            {
                return (None, Some(Request::Terminal(path)));
            }

            return (None, None);
        }

        if let Some(disk) = &drive.service {
            let action = controls(area, drive)
                .find(|(rect, _, _)| rect.contains(x, y))
                .map(|(_, action, _)| action)
                .or_else(|| drive.points.is_empty().then_some(Action::Mount));

            if let Some(action) = action {
                return (None, Some(Request::Command(disk.clone(), action)));
            }
        }

        (root(drive, spaces).cloned(), None)
    }

    pub(super) fn pointer_target(
        &self,
        drive: &Drive,
        spaces: &BTreeMap<PathBuf, Space>,
        area: Rect,
        (x, y): (i32, i32),
    ) -> Option<Rect> {
        if y >= area.y + DRIVE_HEIGHT {
            return (terminal_rect(area).contains(x, y)
                && self
                    .error_for(drive)
                    .is_some_and(|error| error.terminal.is_some()))
            .then(|| terminal_rect(area));
        }

        drive
            .service
            .as_ref()
            .and_then(|_| {
                controls(area, drive).find_map(|(rect, _, _)| rect.contains(x, y).then_some(rect))
            })
            .or_else(|| {
                (drive.service.is_some() && drive.points.is_empty()
                    || root(drive, spaces).is_some())
                .then(|| drive_row(area))
            })
    }

    pub(super) fn queue(&mut self, request: Option<Request>) {
        if request.is_some() {
            self.request = request;
        }
    }
}

fn controls(area: Rect, drive: &Drive) -> impl Iterator<Item = (Rect, Action, IconKind)> {
    [
        (drive.can_eject, Action::Eject, IconKind::Eject),
        (drive.can_unmount, Action::Unmount, IconKind::Minus),
    ]
    .into_iter()
    .filter(|(show, _, _)| *show)
    .enumerate()
    .map(move |(index, (_, action, icon))| {
        (
            Rect::new(
                area.right() - 8 - (index as i32 + 1) * CONTROL_WIDTH,
                area.y,
                CONTROL_WIDTH,
                32,
            ),
            action,
            icon,
        )
    })
}

fn terminal_rect(area: Rect) -> Rect {
    let label = Sections::label_area(area);
    Rect::new(label.x, area.y + DRIVE_HEIGHT + 22, label.width, 21)
}

fn drive_row(area: Rect) -> Rect {
    Rect::new(area.x, area.y, area.width, DRIVE_HEIGHT)
}

pub(super) fn name<'a>(drive: &'a Drive, spaces: &BTreeMap<PathBuf, Space>) -> &'a str {
    root(drive, spaces)
        .and_then(|point| drive.labels.get(point))
        .unwrap_or(&drive.name)
}

pub(super) fn root<'a>(drive: &'a Drive, spaces: &BTreeMap<PathBuf, Space>) -> Option<&'a PathBuf> {
    drive
        .points
        .iter()
        .max_by_key(|point| spaces.get(*point).map_or(0, |space| space.total))
}

pub(super) fn sum(drive: &Drive, spaces: &BTreeMap<PathBuf, Space>) -> Option<Space> {
    if drive.points.is_empty() {
        return None;
    }

    let mut total = 0u64;
    let mut available = 0u64;

    for point in &drive.points {
        let space = spaces.get(point)?;
        total = total.saturating_add(space.total);
        available = available.saturating_add(space.available);
    }

    Some(Space { total, available })
}

fn icon(kind: DeviceKind) -> IconKind {
    match kind {
        DeviceKind::System | DeviceKind::Drive => IconKind::Drive,
        DeviceKind::Usb => IconKind::UsbDrive,
        DeviceKind::Phone => IconKind::Phone,
        DeviceKind::Camera => IconKind::Camera,
    }
}

pub(super) fn paint(
    devices: &Devices,
    brush: &mut Brush,
    area: Rect,
    drive: &Drive,
    (spaces, browsing): (&BTreeMap<PathBuf, Space>, bool),
    (selection, tint): (f32, &impl Fn(Rect) -> f32),
) {
    let body = drive_row(area);
    Sections::paint_highlight_eased(brush, body, selection, tint(body));

    Sections::paint_icon_link(
        brush,
        Rect::new(area.x, area.y, area.width, 32),
        icon(drive.kind()),
        name(drive, spaces),
        State::default(),
        (controls(area, drive).count() as i32 * CONTROL_WIDTH, 0.0),
    );

    for (rect, _, icon) in controls(area, drive) {
        Button::glyph(rect, icon, 0, 15)
            .pointer_tint(tint(rect))
            .paint(brush, State::default());
    }

    let label_area = Sections::label_area(area);
    let bar = Rect::new(label_area.x, area.y + 32, label_area.width, 4);
    if !browsing {
        let value = Rect::new(bar.x, area.y + 37, bar.width, 18);
        let space = sum(drive, spaces);
        let unmounted = drive.points.is_empty();

        if unmounted {
            capacity_outline(brush, bar);
        } else {
            capacity_bar(
                brush,
                bar,
                space.map(|space| (space.available, space.total)),
            );
        }

        // Omit the size first so narrow sidebars preserve the status or free space.
        let label = if let Some(space) = space {
            // One String: the narrow form is a prefix of the full one.
            let mut full = String::new();
            super::super::list::write_bytes(&mut full, space.available);
            let free = full.len();
            full.push_str(" free of ");
            super::super::list::write_bytes(&mut full, space.total);
            if brush.text.measure(&full, CAPACITY_TEXT) > value.width {
                full.truncate(free);
                full.push_str(" free");
            }
            full
        } else if unmounted {
            let mut full = String::from("Not mounted · ");
            super::super::list::write_bytes(&mut full, drive.size);
            if brush.text.measure(&full, CAPACITY_TEXT) > value.width {
                full.truncate("Not mounted".len());
            }
            full
        } else {
            "Measuring space…".into()
        };
        brush.label_left(&label, CAPACITY_TEXT, value, brush.theme.text2);
    }
    if let Some(error) = devices.error_for(drive) {
        let text = Rect::new(bar.x, area.y + DRIVE_HEIGHT, bar.width, 22);
        brush.label_left(&error.text, Style::new(12, 500), text, brush.theme.danger);

        if error.terminal.is_some() {
            let terminal = terminal_rect(area);
            Button::inline(terminal, "Open in terminal", Style::new(12, 550))
                .radius(5)
                .fill(Rgba::default())
                .ink_color(brush.theme.accent)
                .pointer_tint(tint(terminal))
                .paint(brush, State::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_icons_match_devices() {
        assert_eq!(icon(DeviceKind::System), IconKind::Drive);
        assert_eq!(icon(DeviceKind::Drive), IconKind::Drive);
        assert_eq!(icon(DeviceKind::Usb), IconKind::UsbDrive);
        assert_eq!(icon(DeviceKind::Phone), IconKind::Phone);
        assert_eq!(icon(DeviceKind::Camera), IconKind::Camera);
    }
}
