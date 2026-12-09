//! Footer: status text on the left, device gauge and free-space label on the right.

use std::borrow::Cow;

use stilra_app::ui::{Brush, Rect, text::Style};

use super::super::{
    layout::Layout,
    list::bytes,
    sidebar::{Sidebar, gauge},
};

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
        (
            format!(
                "{name} · {} free of {}",
                bytes(space.available),
                bytes(space.total)
            ),
            space,
        )
    });

    paint_footer(brush, layout, &text, device.as_ref());
}

pub(in crate::app) const DEVICE_FOOTER_TEXT: Style = Style::new(11, 450);
/// The device label shrinks below its full width only when the footer cannot fit
/// it beside the status text, and never below this.
const DEVICE_LABEL_MIN: i32 = 96;
const STATUS_TEXT: Style = Style::new(12, 450);
const GAUGE_WIDTH: i32 = 74;
const FOOTER_GAP: i32 = 12;

fn paint_footer(
    brush: &mut Brush,
    layout: Layout,
    status: &str,
    device: Option<&(String, stilra_sys::fs::Space)>,
) {
    let area = layout.footer;
    brush.painter.line(
        Rect::new(area.x, area.y, area.width, 1),
        brush.theme.separator,
    );
    // The device label ends 14 px from the right edge, mirroring the left
    // inset of the status text; the gauge keeps a fixed gap before it.
    let mut reserved = 14;

    if let Some((label, space)) = device {
        // Full label unless the status text and gauge leave too little room.
        let room = area.width
            - 28
            - 2 * FOOTER_GAP
            - GAUGE_WIDTH
            - brush.text.measure(status, STATUS_TEXT);
        let width = brush
            .text
            .measure(label, DEVICE_FOOTER_TEXT)
            .min(room.max(DEVICE_LABEL_MIN));
        let info = Rect::new(area.right() - 14 - width, area.y, width, area.height);
        brush.label_right(label, DEVICE_FOOTER_TEXT, info, brush.theme.text3);
        let bar = Rect::new(
            info.x - FOOTER_GAP - GAUGE_WIDTH,
            area.y + 13,
            GAUGE_WIDTH,
            4,
        );
        gauge(brush, bar, Some(*space));
        reserved = area.right() - bar.x + FOOTER_GAP;
    }

    let status_width = (area.width - 14 - reserved).max(0);
    let status_area = Rect::new(area.x + 14, area.y, status_width, area.height);
    brush.label_left(status, STATUS_TEXT, status_area, brush.theme.text2);
}
