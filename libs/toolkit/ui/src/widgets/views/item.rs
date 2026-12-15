use std::borrow::Cow;

use super::ItemPreview;

/// A tile's preview and optional caption, borrowed or owned by the model.
///
/// ```
/// use stilra_ui::widgets::{GridItem, ItemPreview};
/// let item = GridItem::new(ItemPreview::Glyph("▤", false)).label("Example".into());
/// ```
pub struct GridItem<'a> {
    pub(super) preview: ItemPreview<'a>,
    pub(super) label: Option<Cow<'a, str>>,
    pub(super) expansion: f32,
    pub(super) emblem: Option<crate::IconKind>,
}

impl<'a> GridItem<'a> {
    pub fn new(preview: ItemPreview<'a>) -> Self {
        Self {
            preview,
            label: None,
            expansion: 0.0,
            emblem: None,
        }
    }

    /// Show the whole caption over the tiles below, `progress` of the way from the two-line
    /// label (0) to every line (1).
    pub fn expanded(mut self, progress: f32) -> Self {
        self.expansion = progress.clamp(0.0, 1.0);
        self
    }

    /// A small disc at the preview's lower right, such as the shared-folder mark.
    pub fn emblem(mut self, icon: Option<crate::IconKind>) -> Self {
        self.emblem = icon;
        self
    }

    pub fn label(mut self, label: Cow<'a, str>) -> Self {
        self.label = Some(label);
        self
    }
}

/// The emblem disc over a preview's lower-right corner, on any background.
pub(super) fn paint_emblem(
    brush: &mut crate::widgets::Brush,
    preview: crate::Rect,
    icon: crate::IconKind,
) {
    let size = (preview.width / 3).clamp(16, 24);
    let disc = crate::Rect::new(
        preview.right() - size,
        preview.bottom() - size - 2,
        size,
        size,
    );
    let theme = brush.theme;
    brush
        .painter
        .fill(disc.inset(-2), size / 2 + 2, theme.lock_background);
    crate::widgets::IconDisc::new(disc, icon, 40)
        .fill(theme.card.lerp(theme.text1, 0.18))
        .ink(theme.text1)
        .size(size * 7 / 12)
        .paint(brush);
}
