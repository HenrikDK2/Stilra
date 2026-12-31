//! Fixed-size lock-free flight-recorder ring buffer with zero heap allocations on record.

use std::{
    fmt::Write as _,
    sync::atomic::{AtomicU32, AtomicU64, Ordering, fence},
};

/// Power-of-two slot capacity of the global flight-recorder ring.
pub const CAPACITY: usize = 128;

const CATEGORY_WORDS: usize = 4;
const OP_WORDS: usize = 4;
const DETAIL_WORDS: usize = 8;

const CATEGORY_CAP: usize = CATEGORY_WORDS * 8;
const OP_CAP: usize = OP_WORDS * 8;
const DETAIL_CAP: usize = DETAIL_WORDS * 8;

const _: () = assert!(CAPACITY.is_power_of_two());

struct Slot {
    /// 0 = empty, odd = writer active (`2 * seq - 1`), even = published (`2 * seq`).
    stamp: AtomicU64,
    mono_ns: AtomicU64,
    id: AtomicU64,
    value: AtomicU64,
    lengths: AtomicU32,
    category: [AtomicU64; CATEGORY_WORDS],
    op: [AtomicU64; OP_WORDS],
    detail: [AtomicU64; DETAIL_WORDS],
}

impl Slot {
    const fn empty() -> Self {
        Self {
            stamp: AtomicU64::new(0),
            mono_ns: AtomicU64::new(0),
            id: AtomicU64::new(0),
            value: AtomicU64::new(0),
            lengths: AtomicU32::new(0),
            category: [const { AtomicU64::new(0) }; CATEGORY_WORDS],
            op: [const { AtomicU64::new(0) }; OP_WORDS],
            detail: [const { AtomicU64::new(0) }; DETAIL_WORDS],
        }
    }
}

static NEXT_SEQ: AtomicU64 = AtomicU64::new(1);
static RING: [Slot; CAPACITY] = [const { Slot::empty() }; CAPACITY];

/// One completed entry captured from the flight-recorder ring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlightEntry {
    pub mono_ns: u64,
    pub category: String,
    pub op: String,
    pub id: u64,
    pub value: u64,
    pub detail: String,
}

struct SequencedEntry {
    seq: u64,
    entry: FlightEntry,
}

/// Record a structured diagnostic event into the lock-free flight-recorder ring.
///
/// Performs zero heap allocations and never blocks or spins.
pub fn record(category: &'static str, op: &'static str, id: u64, value: u64, detail: &str) {
    let seq = NEXT_SEQ.fetch_add(1, Ordering::Relaxed);
    let slot_index = ((seq.wrapping_sub(1)) as usize) & (CAPACITY - 1);
    let slot = &RING[slot_index];

    let writing = seq.wrapping_mul(2).wrapping_sub(1);
    let ready = seq.wrapping_mul(2);
    let current = slot.stamp.load(Ordering::Acquire);
    if (current & 1) != 0 || current >= ready {
        return;
    }

    if slot
        .stamp
        .compare_exchange(current, writing, Ordering::SeqCst, Ordering::Relaxed)
        .is_err()
    {
        return;
    }

    let mono_ns = stilra_sys_runtime::time::monotonic_ns();
    slot.mono_ns.store(mono_ns, Ordering::Relaxed);
    slot.id.store(id, Ordering::Relaxed);
    slot.value.store(value, Ordering::Relaxed);

    let cat_len = store_text(&slot.category, category);
    let op_len = store_text(&slot.op, op);
    let detail_len = store_text(&slot.detail, detail);
    let packed = u32::from(cat_len) | (u32::from(op_len) << 8) | (u32::from(detail_len) << 16);
    slot.lengths.store(packed, Ordering::Relaxed);

    slot.stamp.store(ready, Ordering::Release);
}

/// Whether at least one entry has been recorded into the flight-recorder ring.
pub(crate) fn has_entries() -> bool {
    RING.iter()
        .any(|slot| slot.stamp.load(Ordering::Relaxed) != 0)
}

/// Snapshot all consistent entries in chronological order (oldest first).
///
/// Slots currently being overwritten concurrently are skipped without tearing.
pub fn snapshot() -> Vec<FlightEntry> {
    let mut collected = Vec::with_capacity(CAPACITY);

    for slot in &RING {
        if let Some(entry) = read_slot(slot) {
            collected.push(entry);
        }
    }

    collected.sort_unstable_by_key(|item| item.seq);
    collected.into_iter().map(|item| item.entry).collect()
}

/// Format the recent flight-recorder tail, one entry per line (oldest first).
pub fn format_tail() -> String {
    let entries = snapshot();
    if entries.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(entries.len() * 96);

    for entry in &entries {
        write_entry(&mut out, entry);
        out.push('\n');
    }

    out
}

/// Format entries through a caller-supplied projection (for redaction), keeping
/// the newest suffix that fits cleanly at a line boundary within `max_bytes` in
/// chronological order.
pub fn format_projected_tail(
    max_bytes: usize,
    mut project: impl FnMut(&mut FlightEntry),
) -> String {
    let entries = snapshot();
    if entries.is_empty() || max_bytes == 0 {
        return String::new();
    }

    let mut scratch = String::with_capacity((entries.len() * 96).min(max_bytes));
    let mut spans = Vec::with_capacity(entries.len());

    for mut entry in entries.into_iter().rev() {
        project(&mut entry);
        let start = scratch.len();
        write_entry(&mut scratch, &entry);
        scratch.push('\n');

        if scratch.len() > max_bytes {
            scratch.truncate(start);
            break;
        }

        spans.push((start, scratch.len()));
    }

    let mut out = String::with_capacity(scratch.len());

    for (start, end) in spans.into_iter().rev() {
        out.push_str(&scratch[start..end]);
    }

    out
}

/// Format at most `max_entries` newest entries onto a single line for rate-limited error logs.
pub(crate) fn format_inline_tail(max_entries: usize) -> String {
    let entries = snapshot();
    if entries.is_empty() || max_entries == 0 {
        return String::new();
    }

    let start = entries.len().saturating_sub(max_entries);
    let slice = &entries[start..];
    let mut out = String::with_capacity(slice.len() * 96);

    for (index, entry) in slice.iter().enumerate() {
        if index > 0 {
            out.push_str(" | ");
        }

        write_entry(&mut out, entry);
    }

    out
}

#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
pub(crate) fn clear() {
    for slot in &RING {
        slot.stamp.store(0, Ordering::SeqCst);
    }
}

fn store_text<const WORDS: usize>(dest: &[AtomicU64; WORDS], text: &str) -> u8 {
    let max_bytes = WORDS * 8;
    let len = text.floor_char_boundary(text.len().min(max_bytes));
    let bytes = &text.as_bytes()[..len];

    for (index, chunk) in bytes.chunks(8).enumerate() {
        let mut word = [0u8; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        dest[index].store(u64::from_ne_bytes(word), Ordering::Relaxed);
    }

    len as u8
}

fn load_bytes<const WORDS: usize>(src: &[AtomicU64; WORDS], dest: &mut [u8], len: usize) {
    let word_count = len.div_ceil(8).min(WORDS);

    for (index, atom) in src.iter().enumerate().take(word_count) {
        let word = atom.load(Ordering::Relaxed).to_ne_bytes();
        let offset = index * 8;
        let copy_len = (dest.len() - offset).min(8);
        dest[offset..offset + copy_len].copy_from_slice(&word[..copy_len]);
    }
}

fn read_slot(slot: &Slot) -> Option<SequencedEntry> {
    for _ in 0..2 {
        let before = slot.stamp.load(Ordering::Acquire);
        if before == 0 || (before & 1) != 0 {
            return None;
        }

        let mono_ns = slot.mono_ns.load(Ordering::Relaxed);
        let id = slot.id.load(Ordering::Relaxed);
        let value = slot.value.load(Ordering::Relaxed);
        let lengths = slot.lengths.load(Ordering::Relaxed);

        let cat_len = ((lengths & 0xff) as usize).min(CATEGORY_CAP);
        let op_len = (((lengths >> 8) & 0xff) as usize).min(OP_CAP);
        let detail_len = (((lengths >> 16) & 0xff) as usize).min(DETAIL_CAP);

        let mut cat_buf = [0u8; CATEGORY_CAP];
        let mut op_buf = [0u8; OP_CAP];
        let mut detail_buf = [0u8; DETAIL_CAP];

        load_bytes(&slot.category, &mut cat_buf, cat_len);
        load_bytes(&slot.op, &mut op_buf, op_len);
        load_bytes(&slot.detail, &mut detail_buf, detail_len);

        fence(Ordering::SeqCst);
        let after = slot.stamp.load(Ordering::SeqCst);
        if before == after {
            return Some(SequencedEntry {
                seq: before / 2,
                entry: FlightEntry {
                    mono_ns,
                    category: String::from_utf8_lossy(&cat_buf[..cat_len]).into_owned(),
                    op: String::from_utf8_lossy(&op_buf[..op_len]).into_owned(),
                    id,
                    value,
                    detail: String::from_utf8_lossy(&detail_buf[..detail_len]).into_owned(),
                },
            });
        }
    }

    None
}

fn write_entry(out: &mut String, entry: &FlightEntry) {
    let _ok = write!(out, "mono_ns={} category=", entry.mono_ns).is_ok();
    push_sanitized(out, &entry.category);
    out.push_str(" op=");
    push_sanitized(out, &entry.op);
    let _ok = write!(out, " id={} value={}", entry.id, entry.value).is_ok();

    if !entry.detail.is_empty() {
        out.push_str(" detail=");
        push_sanitized(out, &entry.detail);
    }
}

fn push_sanitized(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push(' '),
            other => out.push(other),
        }
    }
}

#[cfg(test)]
mod tests;
