//! Bounded least-recently-used cache keyed by small parameters plus a string.

use super::Label;
use std::{collections::HashMap, hash::Hash};

pub(crate) trait CacheBytes {
    fn cache_bytes(&self) -> usize;
}

impl CacheBytes for Option<Label> {
    fn cache_bytes(&self) -> usize {
        self.as_ref().map_or(0, Label::byte_len)
    }
}

impl CacheBytes for usize {
    fn cache_bytes(&self) -> usize {
        0
    }
}

impl CacheBytes for i32 {
    fn cache_bytes(&self) -> usize {
        0
    }
}

impl CacheBytes for Vec<String> {
    fn cache_bytes(&self) -> usize {
        self.iter().map(String::len).sum()
    }
}

struct Slot<V> {
    value: V,
    bytes: usize,
    /// Tick of the last lookup; the smallest is evicted first.
    used: u64,
}

/// Values per `(params, text)`. Lookups take `&str` and never allocate; only an
/// insert copies the text. Past `capacity` entries or `max_bytes` total weight,
/// the least recently used goes.
pub(crate) struct Lru<P, V> {
    buckets: HashMap<P, HashMap<String, Slot<V>>>,
    len: usize,
    capacity: usize,
    bytes: usize,
    max_bytes: usize,
    tick: u64,
}

impl<P: Copy + Eq + Hash, V: CacheBytes> Lru<P, V> {
    pub fn new(capacity: usize, max_bytes: usize) -> Self {
        Self {
            buckets: HashMap::new(),
            len: 0,
            capacity: capacity.max(1),
            bytes: 0,
            max_bytes: max_bytes.max(1),
            tick: 0,
        }
    }

    /// The cached value, building it with `make` on a miss.
    pub fn get_or_insert_with(&mut self, params: P, text: &str, make: impl FnOnce() -> V) -> &V {
        self.tick += 1;

        let tick = self.tick;

        let slot = self
            .buckets
            .get_mut(&params)
            .and_then(|bucket| bucket.get_mut(text));

        if let Some(slot) = slot {
            slot.used = tick;
        } else {
            let value = make();
            let entry_bytes = text.len().saturating_add(value.cache_bytes());

            while self.len > 0
                && (self.len >= self.capacity
                    || self.bytes.saturating_add(entry_bytes) > self.max_bytes)
            {
                self.evict();
            }

            self.buckets.entry(params).or_default().insert(
                text.to_owned(),
                Slot {
                    value,
                    bytes: entry_bytes,
                    used: tick,
                },
            );
            self.len += 1;
            self.bytes = self.bytes.saturating_add(entry_bytes);
        }

        &self.buckets[&params][text].value
    }

    /// The cached value, which stays as old as it was.
    pub fn get(&self, params: P, text: &str) -> Option<&V> {
        Some(&self.buckets.get(&params)?.get(text)?.value)
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn clear(&mut self) {
        self.buckets.clear();
        self.len = 0;
        self.bytes = 0;
    }

    pub fn clear_and_shrink(&mut self) {
        self.clear();
        self.buckets.shrink_to_fit();
    }

    fn evict(&mut self) {
        let oldest = self
            .buckets
            .iter()
            .flat_map(|(params, bucket)| {
                bucket
                    .iter()
                    .map(move |(text, slot)| (slot.used, *params, text))
            })
            .min_by_key(|(used, _, _)| *used)
            .map(|(_, params, text)| (params, text.clone()));

        let Some((params, text)) = oldest else {
            return;
        };

        let Some(bucket) = self.buckets.get_mut(&params) else {
            return;
        };

        if let Some(removed) = bucket.remove(&text) {
            self.len -= 1;
            self.bytes = self.bytes.saturating_sub(removed.bytes);
        }

        if bucket.is_empty() {
            self.buckets.remove(&params);
        }
    }
}

#[test]
fn plain_labels_share_only_the_shaped_utf8_prefix() {
    use super::{Style, Text};
    let mut text = Text::new("", "");
    let prefix = "a".repeat(4095);
    // Zero height exercises the cache without requiring system fonts.
    for suffix in ["😀", "é", ""] {
        text.label(&format!("{prefix}{suffix}"), Style::mono(12), 0, 1);
    }
    assert_eq!(text.labels.len, 1);
    text.label(&format!("{prefix}b"), Style::mono(12), 0, 1);
    assert_eq!(text.labels.len, 2);
}

#[test]
fn transient_fitted_label_does_not_cache_strings() {
    use super::{Style, Text};
    use stilra_scale::Scale;

    let mut text = Text::new("", "");
    let _ = text.transient_fitted_label("transient-secret", Style::mono(12), 0, 40, Scale::ONE);
    assert_eq!(text.ends.len, 0);
    assert_eq!(text.fitted.len, 0);
    assert_eq!(text.labels.len, 0);
}

#[test]
fn lru_evicts_oldest_entries_when_byte_budget_is_exceeded() {
    let mut cache: Lru<u32, Vec<String>> = Lru::new(64, 32);
    cache.get_or_insert_with(1, "first", || vec!["a".repeat(16)]);
    cache.get_or_insert_with(1, "second", || vec!["b".repeat(16)]);
    assert_eq!(cache.len, 1);
    assert!(cache.bytes <= 32);
}

#[test]
fn text_trim_idle_reclaims_cached_labels_layouts_and_glyphs() {
    use super::{Style, Text};
    use crate::Rect;

    let mut text = Text::hermetic();
    let style = Style::new(14, 400);
    let area = Rect::new(0, 0, 80, 20);
    let before = text.measure("Hello Stilra", style);
    assert!(before > 0);
    assert_eq!(text.glyph_bytes(), 0, "measuring draws no glyphs");
    assert!(
        text.ellipsized("A longer label that must be fitted", style, area, 1)
            .is_some()
    );
    assert!(text.line_end("Prefix measurement test", style, area, 1) > 0);
    assert!(
        !text
            .wrap("Wrapped paragraph across multiple lines", style, 60, 3)
            .is_empty()
    );
    assert!(text.cache_bytes() > 0);
    assert!(text.glyph_bytes() > 0);

    text.trim_idle();
    assert_eq!(text.cache_bytes(), 0);
    assert_eq!(text.glyph_bytes(), 0);
    assert_eq!(text.labels.len, 0);
    assert_eq!(text.fitted.len, 0);
    assert_eq!(text.ends.len, 0);
    assert_eq!(text.widths.len, 0);
    assert_eq!(text.wraps.len, 0);
    assert_eq!(text.measure("Hello Stilra", style), before);
}

#[test]
fn a_measured_width_is_the_advance_of_the_drawn_label() {
    use super::{Style, Text};

    let long = "Wide ".repeat(4000);
    for value in [
        "",
        " ",
        "AVATAR To.",
        "1000.0 KB",
        "Büro\u{301}",
        "a\nb",
        &long,
    ] {
        for style in [Style::new(13, 400), Style::mono(12), Style::new(0, 400)] {
            let (mut measured, mut drawn) = (Text::hermetic(), Text::hermetic());
            let advance = drawn
                .label(value, style, style.px, 1)
                .map_or(0, super::Label::advance);

            assert_eq!(measured.measure(value, style), advance, "{value:.20}");
            // The label answers when it is there already.
            assert_eq!(drawn.measure(value, style), advance, "{value:.20}");
        }
    }
}
