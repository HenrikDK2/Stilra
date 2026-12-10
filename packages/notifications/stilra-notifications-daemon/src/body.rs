use stilra_notifications::Notification;
use stilra_ui::{Text, text::spans::Span, widgets::wrap_body};

pub use stilra_ui::widgets::NOTICE_BODY as BODY;

/// The notification body markup as plain spans for the shared card.
pub fn spans(item: &Notification) -> Vec<Span> {
    item.body_spans
        .iter()
        .map(|span| Span {
            range: span.range.clone(),
            bold: span.bold,
            underline: span.underline,
        })
        .collect()
}

/// Wrap a body for at most `available` (capped at 4) lines.
pub fn body_lines(item: &Notification, text: &mut Text, width: i32, available: i32) -> Vec<String> {
    wrap_body(text, &item.body, &spans(item), width, available)
}
