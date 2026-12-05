use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use files_ops::devices::Drive;
use stilra_app::ui::{Brush, Rect, text::Style};
use stilra_sys::fs::Space;

pub(super) fn root<'a>(drive: &'a Drive, spaces: &BTreeMap<PathBuf, Space>) -> Option<&'a PathBuf> {
    drive
        .points
        .iter()
        .max_by_key(|point| spaces.get(*point).map_or(0, |space| space.total))
}

pub(super) fn sum(drive: &Drive, spaces: &BTreeMap<PathBuf, Space>) -> Option<Space> {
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
    brush: &mut Brush,
    area: Rect,
    drive: &Drive,
    spaces: &BTreeMap<PathBuf, Space>,
    current: &Path,
) {
    if root(drive, spaces).is_some_and(|point| point == current) {
        brush.painter.fill(area.inset(1), 8, brush.theme.soft);
    }

    let title = Rect::new(area.x + 34, area.y + 1, area.width - 44, 21);
    brush.caption(
        "▰",
        Style::new(17, 450),
        Rect::new(area.x + 6, title.y, 23, title.height),
        brush.theme.text2,
    );
    brush.label_left(&drive.name, Style::new(13, 550), title, brush.theme.text1);
    let bar = Rect::new(title.x, area.y + 25, title.width, 4);
    let value = Rect::new(title.x, area.y + 29, title.width, 20);
    let space = sum(drive, spaces);
    gauge(brush, bar, space);
    let label = space.map_or_else(
        || "Measuring space…".into(),
        |space| {
            format!(
                "{} free of {}",
                super::super::list::bytes(space.available),
                super::super::list::bytes(space.total)
            )
        },
    );
    brush.label_left(&label, Style::mono(11), value, brush.theme.text3);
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
