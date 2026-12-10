//! Conflict sheet content and the shared "apply to all" checkbox row.

use files_ops::fileops::Details;
use stilra_app::ui::{
    Brush, Rect,
    interact::State,
    text::Style,
    widgets::{Checkbox, DialogCard, Modal},
};

use super::{checkbox, modal};

pub(super) fn paint_conflict(
    brush: &mut Brush,
    card: DialogCard,
    details: &Details,
    all: bool,
    tint: f32,
) {
    let [name_row, existing, incoming] = modal::conflict_rows(card);

    let name = details
        .destination
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    brush.label_left(&name, Style::new(14, 400), name_row, brush.theme.text1);

    for (area, title, metadata, newer, preview) in [
        (
            existing,
            "Existing",
            &details.existing,
            details.existing_is_newer(),
            &details.existing_preview,
        ),
        (
            incoming,
            "Incoming",
            &details.incoming,
            details.newer(),
            &details.incoming_preview,
        ),
    ] {
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or_else(String::new, |time| {
                stilra_time::TimeZone::utc()
                    .local_time(time.as_secs() as i64)
                    .file_stamp()
            });
        let mut area = area;
        let dimensions = preview.as_ref().map_or_else(String::new, |preview| {
            let scale = brush.painter.scale();
            let image = &preview.image;
            let edge = image.width.max(image.height);
            let width = (24 * image.width / edge).max(1) as i32;
            let height = (24 * image.height / edge).max(1) as i32;
            let picture = Rect::new(area.x, area.y + (area.height - height) / 2, width, height);
            brush.painter.canvas.blit(
                &image.pixels,
                image.width,
                image.height,
                picture.scaled(scale).into(),
            );
            area.x += 32;
            area.width -= 32;
            let (width, height) = preview.source_size;
            format!(" · {width}×{height}")
        });
        let label = format!(
            "{title} · {} bytes{dimensions} · {modified}{}",
            metadata.len(),
            if newer { " · newer" } else { "" }
        );
        brush.label_left(&label, Modal::DETAIL, area, brush.theme.text2);
    }

    if details.other_conflicts > 0 {
        let noun = if details.other_conflicts == 1 {
            "conflict"
        } else {
            "conflicts"
        };
        let label = format!(
            "Use this answer for the other {} {noun}",
            details.other_conflicts
        );
        paint_check(brush, checkbox(card), &label, all, tint);
    }
}

/// "Apply to all" row on the shared toolkit checkbox.
pub(super) fn paint_check(brush: &mut Brush, row: Rect, label: &str, checked: bool, tint: f32) {
    Checkbox::new(row, checked)
        .label(label)
        .pointer_tint(tint)
        .paint(brush, State::default());
}
