mod events;
mod rows;
mod service;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use files_ops::devices::Drive;
use stilra_app::ui::{Brush, Rect, text::Style};
use stilra_sys::{event::Poll, fs::Space};
use stilra_udisks::Action;

const DRIVE_HEIGHT: i32 = 50;
const ERROR_HEIGHT: i32 = 44;
const CONTROL_WIDTH: i32 = 24;

#[derive(Default)]
pub(super) struct Devices {
    poll: Option<Rc<Poll>>,
    link: Option<service::Link>,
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

    pub(super) fn queue(&mut self, request: Option<Request>) {
        if request.is_some() {
            self.request = request;
        }
    }
}

fn controls(area: Rect, drive: &Drive) -> impl Iterator<Item = (Rect, Action, &'static str)> {
    [
        (drive.can_eject, Action::Eject, "⏏"),
        (drive.can_unmount, Action::Unmount, "−"),
    ]
    .into_iter()
    .filter(|(show, _, _)| *show)
    .enumerate()
    .map(move |(index, (_, action, icon))| {
        (
            Rect::new(
                area.right() - (index as i32 + 1) * CONTROL_WIDTH,
                area.y,
                CONTROL_WIDTH,
                23,
            ),
            action,
            icon,
        )
    })
}

fn terminal_rect(area: Rect) -> Rect {
    Rect::new(area.x + 34, area.y + DRIVE_HEIGHT + 22, area.width - 44, 21)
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

pub(super) fn paint(
    devices: &Devices,
    brush: &mut Brush,
    area: Rect,
    drive: &Drive,
    spaces: &BTreeMap<PathBuf, Space>,
    current: &Path,
) {
    if root(drive, spaces).is_some_and(|point| point == current) {
        brush.painter.fill(
            Rect::new(area.x, area.y, area.width, DRIVE_HEIGHT).inset(1),
            8,
            brush.theme.soft,
        );
    }

    let title = Rect::new(
        area.x + 34,
        area.y + 1,
        area.width - 44 - controls(area, drive).count() as i32 * CONTROL_WIDTH,
        21,
    );
    brush.caption(
        if drive.removable { "▯" } else { "▰" },
        Style::new(17, 450),
        Rect::new(area.x + 6, title.y, 23, title.height),
        brush.theme.text2,
    );
    brush.label_left(
        name(drive, spaces),
        Style::new(13, 550),
        title,
        brush.theme.text1,
    );

    for (rect, _, icon) in controls(area, drive) {
        brush.caption(icon, Style::new(15, 500), rect, brush.theme.text2);
    }

    let bar = Rect::new(title.x, area.y + 25, area.width - 44, 4);
    let value = Rect::new(title.x, area.y + 29, bar.width, 20);
    let space = sum(drive, spaces);
    let unmounted = drive.points.is_empty();

    if unmounted {
        brush
            .painter
            .fill(Rect::new(bar.x, bar.y, bar.width, 1), 0, brush.theme.track);
        brush.painter.fill(
            Rect::new(bar.x, bar.bottom() - 1, bar.width, 1),
            0,
            brush.theme.track,
        );
        brush
            .painter
            .fill(Rect::new(bar.x, bar.y + 1, 1, 2), 0, brush.theme.track);
        brush.painter.fill(
            Rect::new(bar.right() - 1, bar.y + 1, 1, 2),
            0,
            brush.theme.track,
        );
    } else {
        gauge(brush, bar, space);
    }

    let label = space.map_or_else(
        || {
            if unmounted {
                format!("Not mounted · {}", super::super::list::bytes(drive.size))
            } else {
                "Measuring space…".into()
            }
        },
        |space| {
            format!(
                "{} free of {}",
                super::super::list::bytes(space.available),
                super::super::list::bytes(space.total)
            )
        },
    );
    brush.label_left(&label, Style::mono(11), value, brush.theme.text3);

    if let Some(error) = devices.error_for(drive) {
        let text = Rect::new(title.x, area.y + DRIVE_HEIGHT, bar.width, 22);
        brush.label_left(&error.text, Style::new(12, 500), text, brush.theme.danger);

        if error.terminal.is_some() {
            brush.label_left(
                "Open in terminal",
                Style::new(12, 550),
                terminal_rect(area),
                brush.theme.accent,
            );
        }
    }
}

pub(in super::super) fn gauge(brush: &mut Brush, area: Rect, space: Option<Space>) {
    brush.painter.fill(area, 2, brush.theme.track);

    if let Some(space) = space.filter(|space| space.total > 0) {
        let fraction = 1.0 - (space.available.min(space.total) as f64 / space.total as f64);
        let filled = Rect::new(
            area.x,
            area.y,
            (f64::from(area.width) * fraction).round() as i32,
            area.height,
        );

        let color = if fraction >= 0.9 {
            brush.theme.danger
        } else {
            brush.theme.accent
        };
        brush.painter.fill(filled, 2, color);
    }
}
