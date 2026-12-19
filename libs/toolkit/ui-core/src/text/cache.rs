//! Bounded least-recently-used cache keyed by small parameters plus a string.

use std::{collections::HashMap, hash::Hash};

struct Slot<V> {
    value: V,
    /// Tick of the last lookup; the smallest is evicted first.
    used: u64,
}

/// Values per `(params, text)`. Lookups take `&str` and never allocate; only an
/// insert copies the text. Past `capacity` entries the least recently used goes.
pub(crate) struct Lru<P, V> {
    buckets: HashMap<P, HashMap<String, Slot<V>>>,
    len: usize,
    capacity: usize,
    tick: u64,
}

impl<P: Copy + Eq + Hash, V> Lru<P, V> {
    pub fn new(capacity: usize) -> Self {
        Self {
            buckets: HashMap::new(),
            len: 0,
            capacity: capacity.max(1),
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
            if self.len >= self.capacity {
                self.evict();
            }

            let value = make();

            self.buckets
                .entry(params)
                .or_default()
                .insert(text.to_owned(), Slot { value, used: tick });
            self.len += 1;
        }

        &self.buckets[&params][text].value
    }

    pub fn clear(&mut self) {
        self.buckets.clear();
        self.len = 0;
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

        bucket.remove(&text);
        self.len -= 1;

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
