//! [`Key`]: a shared, immutable object key. Trace events repeat a handful of key names
//! hundreds of thousands of times; the parser interns them so each name is allocated once
//! (Python shares key strings the same way).

use std::borrow::Borrow;
use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(Arc<str>);

impl Key {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The shared key for `text` (parser keys; bounded by the distinct names in the input).
    pub fn interned(text: &str) -> Self {
        // Long, data-like names remain valid but never outlive their documents here.
        const MAX_CACHED_BYTES: usize = 128;
        if text.len() > MAX_CACHED_BYTES {
            return Self::from(text);
        }

        thread_local! {
            static KEYS: RefCell<HashSet<Arc<str>>> = RefCell::new(HashSet::new());
        }

        KEYS.with(|keys| {
            let mut keys = keys.borrow_mut();

            if let Some(key) = keys.get(text) {
                return Key(Arc::clone(key));
            }

            let key: Arc<str> = Arc::from(text);

            // Keep the table bounded when an input carries data-like keys (ids, paths).
            if keys.len() == 4096 {
                keys.clear();
            }
            keys.insert(Arc::clone(&key));

            Key(key)
        })
    }
}

impl Deref for Key {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for Key {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for Key {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, out)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&*self.0, out)
    }
}

impl PartialEq<str> for Key {
    fn eq(&self, other: &str) -> bool {
        &*self.0 == other
    }
}

impl PartialEq<&str> for Key {
    fn eq(&self, other: &&str) -> bool {
        &*self.0 == *other
    }
}

impl PartialEq<String> for Key {
    fn eq(&self, other: &String) -> bool {
        &*self.0 == other.as_str()
    }
}

impl From<&str> for Key {
    fn from(text: &str) -> Self {
        Key(Arc::from(text))
    }
}

impl From<String> for Key {
    fn from(text: String) -> Self {
        Key(Arc::from(text))
    }
}

impl From<&String> for Key {
    fn from(text: &String) -> Self {
        Key(Arc::from(text.as_str()))
    }
}

impl From<&Key> for Key {
    fn from(key: &Key) -> Self {
        key.clone()
    }
}

impl From<Key> for String {
    fn from(key: Key) -> Self {
        key.0.to_string()
    }
}

impl PartialEq<Key> for String {
    fn eq(&self, key: &Key) -> bool {
        self.as_str() == key.as_str()
    }
}

impl PartialEq<Key> for &str {
    fn eq(&self, key: &Key) -> bool {
        *self == key.as_str()
    }
}

impl From<&Key> for String {
    fn from(key: &Key) -> Self {
        key.0.to_string()
    }
}

#[test]
fn paths_cannot_pin_large_buffers_or_starve_event_keys() {
    let large = Key::interned(&"x".repeat(65536));
    assert_eq!(Arc::strong_count(&large.0), 1);
    for i in 0..5000 {
        drop(Key::interned(&format!("path/{i}")));
    }

    let event = Key::interned("event_after_paths");
    assert!(Arc::ptr_eq(&event.0, &Key::interned("event_after_paths").0));
}
