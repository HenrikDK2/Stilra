//! Footer: status text on the left, device gauge and free-space label on the right.

use std::borrow::Cow;

use stilra_app::ui::{Brush, Rect, Scale, Text, text::Style, widgets::capacity_bar};

use stilra_sys::fs::Space;

use files_dialogs::layout::Layout;
use files_sidebar::Sidebar;

use crate::list::bytes;

/// What the left side of the footer reports.
#[derive(Clone, Copy)]
pub struct StatusLine<'a> {
    pub status: &'a str,
    pub filtering: bool,
    pub grid: bool,
}

pub fn paint_status(
    brush: &mut Brush,
    layout: Layout,
    listing: &files_core::Entries,
    sidebar: &Sidebar,
    current: &std::path::Path,
    line: StatusLine<'_>,
) {
    let StatusLine {
        status,
        filtering,
        grid,
    } = line;
    let text = status_text(listing, status, filtering, grid);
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

fn status_text<'a>(
    listing: &'a files_core::Entries,
    status: &'a str,
    filtering: bool,
    grid: bool,
) -> Cow<'a, str> {
    if !status.is_empty() {
        return Cow::Borrowed(status);
    }

    let count = listing.visible().len();
    let mut selected = 0usize;
    let mut first = None;
    let mut total_size = 0u64;
    let mut known_sizes = 0usize;

    for id in listing.selection() {
        selected += 1;
        if first.is_none() {
            first = Some(id);
        }
        if let Some(size) = listing.size(id) {
            total_size = total_size.saturating_add(size);
            known_sizes += 1;
        }
    }

    if grid
        && selected == 1
        && let Some(name) = first.and_then(|id| listing.name(id))
    {
        return if known_sizes > 0 {
            Cow::Owned(format!(
                "{} · {}",
                name.to_string_lossy(),
                bytes(total_size)
            ))
        } else {
            name.to_string_lossy()
        };
    }

    if selected > 0 {
        if known_sizes > 0 {
            let plus = if known_sizes < selected { "+" } else { "" };
            Cow::Owned(format!(
                "{count} items · {selected} selected · {}{plus}",
                bytes(total_size)
            ))
        } else {
            Cow::Owned(format!("{count} items · {selected} selected"))
        }
    } else if filtering {
        Cow::Owned(format!("{count} of {} items", listing.len()))
    } else {
        Cow::Owned(format!("{count} items"))
    }
}

pub const DEVICE_FOOTER_TEXT: Style = Style::new(11, 450);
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
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn disk_reading_fits_at_output_scale() {
        let mut text = Text::hermetic();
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
        let mut text = Text::hermetic();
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

    #[test]
    fn footer_shows_total_size_for_selected_items_in_list_and_grid() {
        use files_core::{Entries, Kind, Sort};

        let mut entries = Entries::default();
        let a = entries.push("alpha.txt".as_ref(), Kind::File).unwrap();
        let b = entries.push("beta.bin".as_ref(), Kind::File).unwrap();
        let dir = entries.push("folder".as_ref(), Kind::Directory).unwrap();
        entries.set_metadata(a, 1_500, Some(0));
        entries.set_metadata(b, 2_500, Some(0));
        entries.view(Sort::default(), false, "");

        assert_eq!(status_text(&entries, "", false, false), "3 items");
        assert_eq!(
            status_text(&entries, "Custom status", false, false),
            "Custom status"
        );

        // Single file selected in list vs grid view.
        entries.select(a, false);
        assert_eq!(
            status_text(&entries, "", false, false),
            "3 items · 1 selected · 1.5 KB"
        );
        assert_eq!(status_text(&entries, "", false, true), "alpha.txt · 1.5 KB");

        // Multi-select with all known sizes sums them.
        entries.select(b, true);
        assert_eq!(
            status_text(&entries, "", false, false),
            "3 items · 2 selected · 4.0 KB"
        );
        assert_eq!(
            status_text(&entries, "", false, true),
            "3 items · 2 selected · 4.0 KB"
        );

        // Adding an unmeasured directory appends '+' to indicate partial total.
        entries.select(dir, true);
        assert_eq!(
            status_text(&entries, "", false, false),
            "3 items · 3 selected · 4.0 KB+"
        );

        // Selecting only an unmeasured directory omits the size segment.
        entries.select(dir, false);
        assert_eq!(
            status_text(&entries, "", false, false),
            "3 items · 1 selected"
        );
        assert_eq!(status_text(&entries, "", false, true), "folder");

        // Saturating addition does not overflow on extreme sizes.
        entries.set_metadata(a, u64::MAX - 10, Some(0));
        entries.set_metadata(b, 100, Some(0));
        entries.select(a, false);
        entries.select(b, true);
        assert_eq!(
            status_text(&entries, "", false, false),
            format!("3 items · 2 selected · {}", bytes(u64::MAX))
        );
    }
}
