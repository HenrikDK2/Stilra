//! Owner counters sampled by the profile collector.

pub use stilra_trace::profile::memory;

/// Sample the font and glyph caches owned by toolkit text.
#[cfg(feature = "ui")]
pub fn text(text: &crate::ui::Text) {
    memory("memory:Glyph cache", text.glyph_bytes(), 0, (0, 0));
    memory("memory:Font cache", text.font_bytes(), 0, (0, 0));
}
