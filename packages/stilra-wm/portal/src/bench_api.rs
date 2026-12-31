//! Hot and repeated paths of the portal, driven without a bus, wm or PipeWire,
//! for `benches/hot_paths.rs` and `tests/hot_path_alloc.rs`.
#![doc(hidden)]

use crate::permissions::grants::{self, Grant, Persist, source};

pub use wm_portal_capture::bench_api::FrameCycle;
pub use wm_portal_shortcuts::bench::{ShortcutReply, ShortcutStore};

/// `count` permanent grants and their file text.
pub struct GrantsFile {
    entries: Vec<(String, Grant)>,
    text: String,
}

impl GrantsFile {
    pub fn new(count: usize) -> Self {
        let entries: Vec<(String, Grant)> = (0..count)
            .map(|index| {
                let grant = Grant {
                    app_key: format!("org.example.App{index}"),
                    selection: source::Selection {
                        source: source::Source::Output {
                            name: "DP-1".into(),
                        },
                        options: source::Options::default(),
                    },
                    persist: Persist::Permanent,
                    last_used: 1_700_000_000 + index as u64,
                };

                (format!("{index:032x}"), grant)
            })
            .collect();
        let text = grants::encode(entries.iter().map(|(id, grant)| (id, grant)));

        Self { entries, text }
    }

    pub fn encode(&self) -> usize {
        grants::encode(self.entries.iter().map(|(id, grant)| (id, grant))).len()
    }

    pub fn decode(&self) -> usize {
        grants::decode_lines(&self.text).count()
    }
}

/// A fresh restore-data grant id.
pub fn random_id() -> usize {
    grants::random_id().map_or(0, |id| id.len())
}
