//! Indicator card: icon, level bar and caption.

use crate::reading::Reading;
use stilra_ui::{IconKind, Painter, Rect, Text, Theme, text::Style};
use stilra_wlclient::Size;

/// Logical size of the popup.
pub const WIDTH: u32 = 300;
pub const HEIGHT: u32 = 64;

const RADIUS: i32 = 18;
const PADDING: i32 = 20;
const ICON_BOX: i32 = 32;
const ICON_SIZE: i32 = 24;
const BAR_HEIGHT: i32 = 6;
const BAR_GAP: i32 = 14;
const CAPTION_WIDTH: i32 = 64;
const CAPTION: Style = Style::new(14, 600);
const TEXT: Style = Style::new(15, 600);

/// Icon slot passed to the painter's glyph cache.
const ICON_SLOT: usize = 0;

/// Volume icon for a level.
fn volume_icon(reading: &Reading) -> IconKind {
    match reading {
        Reading::Volume { muted: true, .. } => IconKind::VolumeMute,
        Reading::Volume { percent, .. } if *percent < 34 => IconKind::VolumeLow,
        _ => IconKind::VolumeHigh,
    }
}

pub fn paint(painter: &mut Painter, size: Size, text: &mut Text, theme: &Theme, reading: &Reading) {
    let card = Rect::new(0, 0, size.width as i32, size.height as i32);
    painter.fill(card, RADIUS, theme.popover);
    painter.ring(card, RADIUS, 1, theme.border);

    let icon = Rect::new(PADDING, (card.height - ICON_BOX) / 2, ICON_BOX, ICON_BOX);
    let content_left = icon.right() + BAR_GAP;
    let content_right = card.width - PADDING;

    match reading {
        Reading::Volume { .. } => painter.glyph(
            ICON_SLOT,
            volume_icon(reading),
            icon,
            ICON_SIZE,
            theme.text1,
        ),
        Reading::Brightness { .. } => painter.glyph(
            ICON_SLOT,
            IconKind::Brightness,
            icon,
            ICON_SIZE,
            theme.text1,
        ),
        Reading::Caps { .. } => {
            painter.glyph(ICON_SLOT, IconKind::Lock, icon, ICON_SIZE, theme.text1)
        }
        Reading::Microphone { muted } => {
            let kind = if *muted {
                IconKind::MicrophoneOff
            } else {
                IconKind::Microphone
            };
            painter.glyph(ICON_SLOT, kind, icon, ICON_SIZE, theme.text1);
        }
        Reading::Layout(_) => {}
    }

    let caption = reading.caption();

    if let Some(level) = reading.level() {
        let caption_rect = Rect::new(
            content_right - CAPTION_WIDTH,
            icon.y,
            CAPTION_WIDTH,
            ICON_BOX,
        );
        let bar_right = caption_rect.x - BAR_GAP;
        let track = Rect::new(
            content_left,
            (card.height - BAR_HEIGHT) / 2,
            bar_right - content_left,
            BAR_HEIGHT,
        );
        let filled = Rect::new(
            track.x,
            track.y,
            track.width * i32::from(level) / 100,
            track.height,
        );

        painter.fill(track, BAR_HEIGHT / 2, theme.track);

        if !filled.is_empty() {
            painter.fill(filled, BAR_HEIGHT / 2, theme.accent);
        }

        painter.label_ellipsized(text, &caption, CAPTION, caption_rect, theme.text1);
    } else if matches!(reading, Reading::Layout(_)) {
        painter.label_ellipsized(text, &caption, TEXT, card.inset(PADDING), theme.text1);
    } else {
        let line = Rect::new(content_left, icon.y, content_right - content_left, ICON_BOX);
        painter.label_left(text, &caption, TEXT, line, theme.text1);
    }
}
