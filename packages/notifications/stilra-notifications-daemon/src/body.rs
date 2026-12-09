use stilra_notifications::Notification;
use stilra_ui::{Rect, Text, text::Style, widgets::Brush};

pub const BODY: Style = Style::new(14, 400);

pub fn paint_body(
    brush: &mut Brush,
    item: &Notification,
    line: &str,
    area: Rect,
    offset: &mut usize,
) {
    let prefix = line.trim_end_matches('…');
    let Some(start) = item
        .body
        .get(*offset..)
        .and_then(|rest| rest.find(prefix))
        .map(|start| start + *offset)
    else {
        brush.label_left(line, BODY, area, brush.theme.text2);
        return;
    };
    let end = start + prefix.len();
    *offset = end;

    if item.body_spans.is_empty() {
        brush.label_left(line, BODY, area, brush.theme.text2);
        return;
    }

    let mut x = area.x;
    let mut at = start;
    let clip = brush.painter.clip();
    brush.painter.set_clip(clip.intersection(area));
    let mut paint = |copy: &str, bold, underline| {
        let style = if bold { BODY.with_weight(600) } else { BODY };
        let width = brush.text.measure(copy, style).min(area.right() - x).max(0);

        if width == 0 {
            return;
        }

        brush.label_at(copy, style, x, area.y, brush.theme.text2);

        if underline {
            brush
                .painter
                .line(Rect::new(x, area.bottom() - 3, width, 1), brush.theme.text2);
        }

        x += width;
    };

    for span in item
        .body_spans
        .iter()
        .filter(|span| span.range.end > start && span.range.start < end)
    {
        let from = span.range.start.max(start);
        let to = span.range.end.min(end);
        paint(&item.body[at..from], false, false);
        paint(&item.body[from..to], span.bold, span.underline);
        at = to;
    }

    paint(&item.body[at..end], false, false);
    paint(&line[prefix.len()..], false, false);
    brush.painter.set_clip(clip);
}

/// Wrap a body for at most `available` (capped at 4) lines.
pub fn body_lines(item: &Notification, text: &mut Text, width: i32, available: i32) -> Vec<String> {
    if available <= 0 || item.body.is_empty() {
        return vec![];
    }

    let style = if item.body_spans.iter().any(|span| span.bold) {
        BODY.with_weight(600)
    } else {
        BODY
    };

    text.wrap(&item.body, style, width, available.min(4) as usize)
        .to_vec()
}
