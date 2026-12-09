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
}

impl<'a> GridItem<'a> {
    pub fn new(preview: ItemPreview<'a>) -> Self {
        Self {
            preview,
            label: None,
            expansion: 0.0,
        }
    }

    /// Show the whole caption over the tiles below, `progress` of the way from the two-line
    /// label (0) to every line (1).
    pub fn expanded(mut self, progress: f32) -> Self {
        self.expansion = progress.clamp(0.0, 1.0);
        self
    }

    pub fn label(mut self, label: Cow<'a, str>) -> Self {
        self.label = Some(label);
        self
    }
}
