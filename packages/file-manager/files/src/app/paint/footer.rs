//! Footer: status text on the left, device gauge and free-space label on the right.

use std::borrow::Cow;

use stilra_app::ui::{Brush, Rect, Scale, Text, text::Style, widgets::capacity_bar};

use stilra_sys::fs::Space;

use super::super::{layout::Layout, list::bytes, sidebar::Sidebar};

pub(super) fn paint_status(
    brush: &mut Brush,
    layout: Layout,
    listing: &files_core::Entries,
    sidebar: &Sidebar,
    current: &std::path::Path,
    (status, filtering, grid): (&str, bool, bool),
) {
    let count = listing.visible().len();
    let selected = listing.selection().count();

    let name = (grid && selected == 1)
        .then(|| listing.selection().next())
        .flatten()
        .and_then(|id| listing.name(id));
    let text = if !status.is_empty() {
        Cow::Borrowed(status)
    } else if let Some(name) = name {
        name.to_string_lossy()
    } else if selected > 0 {
        Cow::Owned(format!("{count} items · {selected} selected"))
    } else if filtering {
        Cow::Owned(format!("{count} of {} items", listing.len()))
    } else {
        Cow::Owned(format!("{count} items"))
    };
    let device = sidebar.current_space(current).map(|(name, space)| {
        let label = match space {
            Some(space) => format!(
                "{name} · {} free of {}",
                bytes(space.available),
                bytes(space.total)
            ),
            None => name.to_owned(),
        };
        (label, space)
    });

    paint_footer(brush, layout, &text, device.as_ref());
}

pub(in crate::app) const DEVICE_FOOTER_TEXT: Style = Style::new(11, 450);
/// Let long selections yield before cutting the device label below this width.
const DEVICE_LABEL_MIN: i32 = 96;
const STATUS_TEXT: Style = Style::new(12, 450);
const GAUGE_WIDTH: i32 = 74;
const GAUGE_SPACE: i32 = GAUGE_WIDTH + FOOTER_GAP;
const FOOTER_GAP: i32 = 12;

fn paint_footer(
    brush: &mut Brush,
    layout: Layout,
    status: &str,
    device: Option<&(String, Option<Space>)>,
) {
    let area = layout.footer;
    brush.separator(Rect::new(area.x, area.y, area.width, 1));
    // The device label ends 14 px from the right edge, mirroring the left
    // inset of the status text; the gauge keeps a fixed gap before it.
    let mut reserved = 14;

    if let Some((label, space)) = device {
        let gauge = if space.is_some() { GAUGE_SPACE } else { 0 };
        let (width, full) = device_width(
            brush.text,
            brush.painter.scale(),
            area,
            status,
            label,
            gauge,
        );
        let info = Rect::new(area.right() - 14 - width, area.y, width, area.height);
        if width == full {
            // Skip the ellipsis fitter’s 96-character limit when the whole name fits.
            brush.label(label, DEVICE_FOOTER_TEXT, info, brush.theme.text3);
        } else if width >= DEVICE_FOOTER_TEXT.px + 2 {
            brush.label_right(label, DEVICE_FOOTER_TEXT, info, brush.theme.text3);
        }
        if let Some(space) = space
            && area.width >= 28 + gauge
        {
            let bar = Rect::new(info.x - gauge, area.y + 13, GAUGE_WIDTH, 4);
            capacity_bar(brush, bar, Some((space.available, space.total)));
            reserved = area.right() - bar.x + FOOTER_GAP;
        } else if width > 0 {
            reserved = area.right() - info.x + FOOTER_GAP;
        }
    }

    let status_width = (area.width - 14 - reserved).max(0);
    let status_area = Rect::new(area.x + 14, area.y, status_width, area.height);
    if status_width >= STATUS_TEXT.px + 2 {
        brush.label_left(status, STATUS_TEXT, status_area, brush.theme.text2);
    }
}

fn device_width(
    text: &mut Text,
    scale: Scale,
    area: Rect,
    status: &str,
    label: &str,
    gauge: i32,
) -> (i32, i32) {
    // Match label_right's scaled mask including both margins. The unscaled
    // advance alone makes the fitter ellipsize even in a wide window.
    let mut width = |value: &str, style| {
        text.label(value, style, area.height, scale)
            .map_or(0, |label| scale.logical_ceil(label.width()))
    };
    let available = (area.width - 28 - gauge).max(0);
    let room = available - FOOTER_GAP - width(status, STATUS_TEXT).min(96);
    let full = width(label, DEVICE_FOOTER_TEXT);
    (full.min(room.max(DEVICE_LABEL_MIN).min(available)), full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_reading_fits_at_output_scale() {
        let mut text = Text::new("Inter", "monospace");
        let area = Rect::new(0, 0, 1254, 30);
        for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
            for label in [
                "Projects on studio.local · 654.0 GB free of 1.0 TB",
                "root · 987.3 GB free of 1.0 TB",
                "External backup volume · 987.3 GB free of 1.0 TB",
            ] {
                let (width, _) =
                    device_width(&mut text, scale, area, "4 items", label, GAUGE_SPACE);
                let full = text
                    .label(label, DEVICE_FOOTER_TEXT, area.height, scale)
                    .unwrap()
                    .width();
                assert_eq!(width, scale.logical_ceil(full));
                let (selected, _) = device_width(
                    &mut text,
                    scale,
                    area,
                    &"selection".repeat(32),
                    label,
                    GAUGE_SPACE,
                );
                assert_eq!(selected, width);
            }
        }
    }

    #[test]
    fn narrow_footer_keeps_gauge_and_text_inside_insets() {
        let mut text = Text::new("Inter", "monospace");
        let label = "Backup volume · 987.3 GB free of 1.0 TB";
        for width in [180, 320, 420] {
            let area = Rect::new(0, 0, width, 30);
            let (reading, _) = device_width(
                &mut text,
                Scale::ONE,
                area,
                &"selection".repeat(20),
                label,
                GAUGE_SPACE,
            );
            assert!(reading > 0);
            assert!(reading + 28 + GAUGE_WIDTH + FOOTER_GAP <= width);
        }
    }
}
