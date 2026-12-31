//! Exact accounting of every device allocation: live and peak bytes, allocation counts and the
//! largest driver alignment, per use ([`Category`]) and in total. Sizes are what the driver
//! reported in `VkMemoryRequirements`, so they include its padding. Updates are relaxed atomics
//! plus one short handle-table lock per allocation or free; reads never lock.
//!
//! On cloud hosts the driver is lavapipe, so every figure is [`SIMULATED`] until confirmed on
//! owner hardware.
use super::ffi::MemoryRequirements;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[cfg(test)]
mod tests;

/// Figures come from the software driver of cloud hosts, not GPU hardware.
pub const SIMULATED: bool = true;

pub use stilra_sys_vulkan_api::vk::Category;

const COUNT: usize = Category::ALL.len();
/// Slot of the all-category total.
const TOTAL: usize = COUNT;

/// Counters of one category (or of all).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub live_bytes: usize,
    /// Highest `live_bytes` since start or the last [`reset_peak`].
    pub peak_bytes: usize,
    /// Allocations made since start.
    pub allocations: usize,
    pub live_allocations: usize,
    /// Largest driver-reported alignment seen.
    pub max_alignment: usize,
}

#[derive(Default)]
struct Slot {
    live: AtomicUsize,
    peak: AtomicUsize,
    allocations: AtomicUsize,
    live_count: AtomicUsize,
    alignment: AtomicUsize,
}

impl Slot {
    fn add(&self, size: usize, alignment: usize) {
        let live = self.live.fetch_add(size, Relaxed) + size;
        self.peak.fetch_max(live, Relaxed);
        self.allocations.fetch_add(1, Relaxed);
        self.live_count.fetch_add(1, Relaxed);
        self.alignment.fetch_max(alignment, Relaxed);
    }

    fn sub(&self, size: usize) {
        self.live.fetch_sub(size, Relaxed);
        self.live_count.fetch_sub(1, Relaxed);
    }

    fn tally(&self) -> Tally {
        Tally {
            live_bytes: self.live.load(Relaxed),
            peak_bytes: self.peak.load(Relaxed),
            allocations: self.allocations.load(Relaxed),
            live_allocations: self.live_count.load(Relaxed),
            max_alignment: self.alignment.load(Relaxed),
        }
    }
}

/// Handles are pointers or small counters that the driver chose, not attacker input: one
/// multiplication spreads them over the table.
#[derive(Default)]
struct HandleHasher(u64);

impl Hasher for HandleHasher {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_usize(self.0 as usize ^ usize::from(*byte));
        }
    }

    #[inline]
    fn write_usize(&mut self, value: usize) {
        self.0 = (value as u64)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .rotate_left(26);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

/// An allocation whose handle the driver has handed out again.
struct Shadowed {
    handle: usize,
    category: Category,
    size: usize,
}

/// Live allocations by handle, so a free is one lookup however many are live.
struct Live {
    by_handle: HashMap<usize, (Category, usize), BuildHasherDefault<HandleHasher>>,
    /// Earlier allocations whose handle was handed out again while they lived. Vulkan allows
    /// equal non-dispatchable handles, so keep their bytes until their own free.
    shadowed: Vec<Shadowed>,
}

/// Counters per category plus the handle table that lets frees find their category.
pub struct Ledger {
    slots: [Slot; COUNT + 1],
    /// Category and size of live allocations.
    live: Mutex<Live>,
    /// Total live bytes at the last [`Ledger::reset_peak`].
    base: AtomicUsize,
}

impl Default for Ledger {
    fn default() -> Self {
        Self::new()
    }
}

impl Ledger {
    pub const fn new() -> Self {
        Self {
            slots: [const {
                Slot {
                    live: AtomicUsize::new(0),
                    peak: AtomicUsize::new(0),
                    allocations: AtomicUsize::new(0),
                    live_count: AtomicUsize::new(0),
                    alignment: AtomicUsize::new(0),
                }
            }; COUNT + 1],
            live: Mutex::new(Live {
                by_handle: HashMap::with_hasher(BuildHasherDefault::new()),
                shadowed: Vec::new(),
            }),
            base: AtomicUsize::new(0),
        }
    }

    pub fn record(&self, handle: usize, category: Category, size: usize, alignment: usize) {
        if handle == 0 {
            return;
        }
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((category, size)) = live.by_handle.insert(handle, (category, size)) {
            live.shadowed.push(Shadowed {
                handle,
                category,
                size,
            });
        }
        self.slots[category as usize].add(size, alignment);
        self.slots[TOTAL].add(size, alignment);
    }

    pub fn release(&self, handle: usize) {
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        let shadowed = live
            .shadowed
            .iter()
            .position(|entry| entry.handle == handle);
        let freed = match shadowed {
            Some(at) => {
                let Shadowed { category, size, .. } = live.shadowed.swap_remove(at);
                Some((category, size))
            }
            None => live.by_handle.remove(&handle),
        };

        if let Some((category, size)) = freed {
            self.slots[category as usize].sub(size);
            self.slots[TOTAL].sub(size);
        }
    }

    pub fn tallies(&self) -> ([Tally; COUNT], Tally) {
        (
            std::array::from_fn(|index| self.slots[index].tally()),
            self.slots[TOTAL].tally(),
        )
    }

    /// Peaks restart from the current live bytes, which become the baseline of [`Self::peak_growth`].
    pub fn reset_peak(&self) {
        let _hold = self.live.lock().unwrap_or_else(|e| e.into_inner());
        for slot in &self.slots {
            slot.peak.store(slot.live.load(Relaxed), Relaxed);
        }
        self.base
            .store(self.slots[TOTAL].live.load(Relaxed), Relaxed);
    }

    /// Total peak above the live bytes at the last reset.
    pub fn peak_growth(&self) -> usize {
        let peak = self.slots[TOTAL].peak.load(Relaxed);
        peak.saturating_sub(self.base.load(Relaxed))
    }
}

static LEDGER: Ledger = Ledger::new();

pub fn record(handle: super::Handle, category: Category, requirements: &MemoryRequirements) {
    let (size, alignment) = (requirements.size, requirements.alignment);
    LEDGER.record(handle as usize, category, size as usize, alignment as usize);
}

pub fn release(handle: super::Handle) {
    LEDGER.release(handle as usize);
}

/// Live tagged allocation bytes per category.
/// ```
/// for (category, bytes) in stilra_sys_vulkan_device::alloc_tag::tagged_memory() {
///     println!("{}: {bytes}", category.label());
/// }
/// ```
pub fn tagged_memory() -> [(Category, usize); COUNT] {
    let (tags, _) = LEDGER.tallies();
    std::array::from_fn(|index| (Category::ALL[index], tags[index].live_bytes))
}

/// Per-category and total counters; the figures are [`SIMULATED`] on cloud hosts.
pub fn memory_tallies() -> ([(Category, Tally); COUNT], Tally) {
    let (tags, total) = LEDGER.tallies();
    (
        std::array::from_fn(|index| (Category::ALL[index], tags[index])),
        total,
    )
}

/// Restart every peak from the current live bytes (scenario start).
pub fn reset_memory_peak() {
    LEDGER.reset_peak();
}

/// Most bytes the scenario held above its start since [`reset_memory_peak`].
pub fn memory_peak_growth() -> usize {
    LEDGER.peak_growth()
}

/// One-line bench helper: `just bench CRATE FILTER --counters` then reports `vram_sim`, the
/// simulated device bytes one call holds at peak. Call once from the bench `main`.
pub fn register_bench_probe() {
    stilra_sys::bench_host::register_vram_probe(reset_memory_peak, || memory_peak_growth() as u64);
}

/// `"sim":{…}` gauge object: totals and per-tag live, peak, count and alignment, marked
/// `"simulated":true`. Leaves are under `vram.sim.*`.
pub fn write_sim_json(out: &mut impl std::io::Write) -> std::io::Result<()> {
    let (tags, total) = memory_tallies();
    let fields = |out: &mut dyn std::io::Write, t: &Tally| {
        write!(
            out,
            r#""live_bytes":{},"peak_bytes":{},"allocations":{},"live_allocations":{},"max_alignment":{}"#,
            t.live_bytes, t.peak_bytes, t.allocations, t.live_allocations, t.max_alignment
        )
    };
    write!(out, r#""sim":{{"simulated":{SIMULATED},"#)?;
    fields(out, &total)?;
    out.write_all(br#","tags":{"#)?;
    for (index, (category, tally)) in tags.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }
        write!(out, r#""{}":{{"#, category.key())?;
        fields(out, tally)?;
        out.write_all(b"}")?;
    }
    out.write_all(b"}}")
}
