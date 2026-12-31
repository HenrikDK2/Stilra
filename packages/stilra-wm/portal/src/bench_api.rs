//! Hot and repeated paths of the portal, driven without a bus, wm or PipeWire,
//! for `benches/hot_paths.rs` and `tests/hot_path_alloc.rs`.
#![doc(hidden)]

use crate::{
    capture::stream::{
        damage::Damage,
        slots::{Pacer, Slots},
    },
    permissions::grants::{self, Grant, Persist, source},
    shortcuts,
};

use stilra_pipewire::meta::Region;

/// The slot, damage and pacing bookkeeping of one delivered frame.
pub struct FrameCycle {
    slots: Slots,
    damage: Damage,
    pacer: Pacer,
    last: Option<u32>,
    now_ns: u64,
}

impl Default for FrameCycle {
    fn default() -> Self {
        Self {
            slots: Slots::new(0).reoffered(4, true),
            damage: Damage::default(),
            pacer: Pacer::new(60, 144),
            last: None,
            now_ns: 0,
        }
    }
}

impl FrameCycle {
    pub fn frame(&mut self, rects: u32) -> usize {
        self.now_ns += 16_666_667;

        if self.pacer.arm_at(self.now_ns).is_some() {
            return 0;
        }

        let Some(slot) = self.slots.arm() else {
            return 0;
        };

        for index in 0..rects {
            self.damage.add(Region {
                x: index as i32 * 8,
                y: index as i32 * 4,
                width: 32,
                height: 16,
            });
        }

        self.slots.filled(slot);
        let count = self.damage.rects().len();
        self.damage.clear();
        self.pacer.frame(self.now_ns);
        self.slots.published(slot, self.last.replace(slot));

        count
    }
}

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
pub fn random_hex(bytes: usize) -> usize {
    grants::random_hex(bytes).map_or(0, |id| id.len())
}

pub use shortcuts::bench::{ShortcutReply, ShortcutStore};
