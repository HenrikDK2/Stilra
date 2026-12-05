use super::Brush;
use crate::{IconKind, Rect, text::Style};

const RADIUS: i32 = 18;
const PADDING: i32 = 20;
const ICON_BOX: i32 = 32;
const BAR_HEIGHT: i32 = 6;
const BAR_GAP: i32 = 14;
const CAPTION_WIDTH: i32 = 64;
const CAPTION: Style = Style::new(14, 600);
const TEXT: Style = Style::new(15, 600);

/// Popup card with a caption and optional icon and progress bar.
///
/// ```
/// use stilra_ui::{IconKind, widgets::Indicator};
///
/// let popup = Indicator::new("20%").icon(IconKind::Brightness).level(20);
/// let (width, height) = Indicator::SIZE;
/// assert!(width > height);
/// ```
pub struct Indicator<'a> {
    caption: &'a str,
    icon: Option<IconKind>,
    level: Option<u16>,
}

impl<'a> Indicator<'a> {
    /// Recommended logical size.
    pub const SIZE: (u32, u32) = (300, 64);

    pub fn new(caption: &'a str) -> Self {
        Self {
            caption,
            icon: None,
            level: None,
        }
    }

    pub fn icon(mut self, icon: IconKind) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn level(mut self, percent: u16) -> Self {
        self.level = Some(percent.min(100));
        self
    }

    /// Paint using a stable glyph cache slot supplied by the caller.
    pub fn paint(&self, brush: &mut Brush, card: Rect, cache_slot: usize) {
        let theme = brush.theme;
        brush.painter.fill(card, RADIUS, theme.popover);
        brush.painter.ring(card, RADIUS, 1, theme.border);

        let icon = Rect::new(
            card.x + PADDING,
            card.y + (card.height - ICON_BOX) / 2,
            ICON_BOX,
            ICON_BOX,
        );

        let left = if let Some(kind) = self.icon {
            brush.painter.glyph(cache_slot, kind, icon, 24, theme.text1);
            icon.right() + BAR_GAP
        } else {
            icon.x
        };
        let line = Rect::new(left, icon.y, card.right() - PADDING - left, ICON_BOX);

        if let Some(level) = self.level {
            self.paint_level(brush, line, level);
        } else if self.icon.is_some() {
            brush
                .painter
                .label_left(brush.text, self.caption, TEXT, line, theme.text1);
        } else {
            brush.painter.label_ellipsized(
                brush.text,
                self.caption,
                TEXT,
                card.inset(PADDING),
                theme.text1,
            );
        }
    }

    fn paint_level(&self, brush: &mut Brush, line: Rect, level: u16) {
        let caption = Rect::new(
            line.right() - CAPTION_WIDTH,
            line.y,
            CAPTION_WIDTH,
            line.height,
        );
        let track = Rect::new(
            line.x,
            line.y + (line.height - BAR_HEIGHT) / 2,
            caption.x - BAR_GAP - line.x,
            BAR_HEIGHT,
        );
        let filled = Rect::new(
            track.x,
            track.y,
            track.width * i32::from(level) / 100,
            track.height,
        );
        let theme = brush.theme;
        brush.painter.fill(track, BAR_HEIGHT / 2, theme.track);

        if !filled.is_empty() {
            brush.painter.fill(filled, BAR_HEIGHT / 2, theme.accent);
        }

        brush
            .painter
            .label_ellipsized(brush.text, self.caption, CAPTION, caption, theme.text1);
    }
}
