use super::Brush;
use crate::{IconKind, Rect, Rgba, text::Style};

const RADIUS: i32 = 22;
const ICON_TOP: i32 = 24;
const ICON_BOX: i32 = 72;
const ICON_SIZE: i32 = 64;
const CAPTION: Style = Style::new(17, 400);
const CAPTION_TOP: i32 = 108;
const CAPTION_HEIGHT: i32 = 28;

/// Large feedback card: a big glyph over a caption on popover glass, drawn in the
/// accent color or, for a warning, the danger color.
///
/// ```text
/// use stilra_ui::{IconKind, widgets::FeedbackCard};
///
/// let card = FeedbackCard::new("Microphone muted", IconKind::MicrophoneOff).warning(true);
/// let (width, height) = FeedbackCard::SIZE;
/// assert!(width > 48 && height > 48);
/// ```
pub struct FeedbackCard<'a> {
    caption: &'a str,
    icon: IconKind,
    warning: bool,
}

impl<'a> FeedbackCard<'a> {
    /// Recommended logical size.
    pub const SIZE: (u32, u32) = (232, 156);

    pub fn new(caption: &'a str, icon: IconKind) -> Self {
        Self {
            caption,
            icon,
            warning: false,
        }
    }

    pub fn warning(mut self, warning: bool) -> Self {
        self.warning = warning;
        self
    }

    /// Paint at `opacity` (0 to 1) so the card can fade out.
    pub fn paint(&self, brush: &mut Brush, card: Rect, opacity: f32) {
        let theme = brush.theme;
        let fade = |mut color: Rgba| {
            color.alpha = (f32::from(color.alpha) * opacity).round() as u8;
            color
        };

        brush
            .painter
            .glass(card, RADIUS, fade(theme.popover), theme.frost, false);
        brush.painter.ring(card, RADIUS, 1, fade(theme.border));

        let ink = if self.warning {
            theme.danger
        } else {
            theme.accent
        };
        let icon = Rect::new(card.x, card.y + ICON_TOP, card.width, ICON_BOX);
        brush
            .painter
            .glyph(0, self.icon, icon, ICON_SIZE, fade(ink));

        let line = Rect::new(
            card.x + 12,
            card.y + CAPTION_TOP,
            card.width - 24,
            CAPTION_HEIGHT,
        );
        brush.label_ellipsized(self.caption, CAPTION, line, fade(theme.text1));
    }
}
