//! Exact accounting of every device allocation: live and peak bytes, allocation counts and the
//! largest driver alignment, per use ([`Category`]) and in total. Sizes are what the driver
//! reported in `VkMemoryRequirements`, so they include its padding. Updates are relaxed atomics
//! plus one short handle-table lock per allocation or free; reads never lock.
//!
//! On cloud hosts the driver is lavapipe, so every figure is [`SIMULATED`] until confirmed on
//! owner hardware.
use super::ffi::MemoryRequirements;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[cfg(test)]
mod tests;

/// Figures come from the software driver of cloud hosts, not GPU hardware.
pub const SIMULATED: bool = true;

/// Why an allocation exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Scanout,
    ClientImport,
    ShmUpload,
    RenderTargets,
    Staging,
    Cursor,
    Other,
}

const COUNT: usize = 7;
/// Slot of the all-category total.
const TOTAL: usize = COUNT;

impl Category {
    pub const ALL: [Category; COUNT] = [
        Category::Scanout,
        Category::ClientImport,
        Category::ShmUpload,
        Category::RenderTargets,
        Category::Staging,
        Category::Cursor,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Scanout => "scanout",
            Category::ClientImport => "client import",
            Category::ShmUpload => "shm upload",
            Category::RenderTargets => "render targets",
            Category::Staging => "staging",
            Category::Cursor => "cursor",
            Category::Other => "other",
        }
    }

    /// Key of the profile gauge (`vram.sim.tags.KEY.*`).
    pub fn key(self) -> &'static str {
        match self {
            Category::Scanout => "scanout",
            Category::ClientImport => "client_import",
            Category::ShmUpload => "texture_cache",
            Category::RenderTargets => "render_targets",
            Category::Staging => "staging",
            Category::Cursor => "cursor",
            Category::Other => "other",
        }
    }
}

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

/// Counters per category plus the handle table that lets frees find their category.
pub(super) struct Ledger {
    slots: [Slot; COUNT + 1],
    /// `(handle, category, size)` of live allocations.
    live: Mutex<Vec<(usize, Category, usize)>>,
    /// Total live bytes at the last [`Ledger::reset_peak`].
    base: AtomicUsize,
}

impl Ledger {
    pub(super) const fn new() -> Self {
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
            live: Mutex::new(Vec::new()),
            base: AtomicUsize::new(0),
        }
    }

    pub(super) fn record(&self, handle: usize, category: Category, size: usize, alignment: usize) {
        if handle == 0 {
            return;
        }
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        live.push((handle, category, size));
        self.slots[category as usize].add(size, alignment);
        self.slots[TOTAL].add(size, alignment);
    }

    pub(super) fn release(&self, handle: usize) {
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = live.iter().position(|entry| entry.0 == handle) {
            let (_, category, size) = live.swap_remove(at);
            self.slots[category as usize].sub(size);
            self.slots[TOTAL].sub(size);
        }
    }

    pub(super) fn tallies(&self) -> ([Tally; COUNT], Tally) {
        (
            std::array::from_fn(|index| self.slots[index].tally()),
            self.slots[TOTAL].tally(),
        )
    }

    /// Peaks restart from the current live bytes, which become the baseline of [`Self::peak_growth`].
    pub(super) fn reset_peak(&self) {
        let _hold = self.live.lock().unwrap_or_else(|e| e.into_inner());
        for slot in &self.slots {
            slot.peak.store(slot.live.load(Relaxed), Relaxed);
        }
        self.base
            .store(self.slots[TOTAL].live.load(Relaxed), Relaxed);
    }

    /// Total peak above the live bytes at the last reset.
    pub(super) fn peak_growth(&self) -> usize {
        let peak = self.slots[TOTAL].peak.load(Relaxed);
        peak.saturating_sub(self.base.load(Relaxed))
    }
}

static LEDGER: Ledger = Ledger::new();

pub(super) fn record(handle: super::Handle, category: Category, requirements: &MemoryRequirements) {
    let (size, alignment) = (requirements.size, requirements.alignment);
    LEDGER.record(handle as usize, category, size as usize, alignment as usize);
}

pub(super) fn release(handle: super::Handle) {
    LEDGER.release(handle as usize);
}

/// Live tagged allocation bytes per category.
/// ```
/// for (category, bytes) in stilra_sys_vulkan::vk::tagged_memory() {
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
