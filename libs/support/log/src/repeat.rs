//! Rate-limited repeat suppression for identical rapid log records.

use std::{
    fmt::{self, Write as _},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use super::Level;

const CATEGORY_CAP: usize = 32;
pub(crate) const SUPPRESS_WINDOW_NS: u64 = 1_000_000_000;

#[derive(Clone, Copy)]
pub(crate) struct SuppressedSummary {
    pub(crate) level: Level,
    category: [u8; CATEGORY_CAP],
    category_len: u8,
    pub(crate) count: u64,
}

impl SuppressedSummary {
    pub(crate) fn category(&self) -> &str {
        let len = usize::from(self.category_len).min(CATEGORY_CAP);
        std::str::from_utf8(&self.category[..len]).unwrap_or("unknown")
    }
}

pub(crate) enum RepeatDecision {
    Suppress,
    Emit(Option<SuppressedSummary>),
}

const COUNT_BITS: u32 = 32;
const COUNT_MASK: u64 = (1u64 << COUNT_BITS) - 1;

fn pack(epoch: u32, count: u64) -> u64 {
    (u64::from(epoch) << COUNT_BITS) | (count & COUNT_MASK)
}

fn unpack_epoch(value: u64) -> u32 {
    (value >> COUNT_BITS) as u32
}

fn unpack_count(value: u64) -> u64 {
    value & COUNT_MASK
}

struct RepeatState {
    epoch: u32,
    signature: u64,
    window_start_ns: u64,
    level: Level,
    category: [u8; CATEGORY_CAP],
    category_len: u8,
}

impl RepeatState {
    const fn new() -> Self {
        Self {
            epoch: 0,
            signature: 0,
            window_start_ns: 0,
            level: Level::Info,
            category: [0; CATEGORY_CAP],
            category_len: 0,
        }
    }

    fn set_category(&mut self, value: &str) {
        let len = value.floor_char_boundary(value.len().min(CATEGORY_CAP));
        self.category[..len].copy_from_slice(&value.as_bytes()[..len]);
        self.category_len = len as u8;
    }
}

/// Coalesces identical rapid log records within [`SUPPRESS_WINDOW_NS`] before
/// queue admission so error storms never overflow the 256-slot channel.
pub(crate) struct RepeatGate {
    /// Packed `(epoch << 32) | suppressed_count`: 0 = empty, odd = transition
    /// in progress, even = active window whose signature/window_start_ns are stable.
    epoch_count: AtomicU64,
    signature: AtomicU64,
    window_start_ns: AtomicU64,
    state: Mutex<RepeatState>,
}

impl RepeatGate {
    pub(crate) fn new() -> Self {
        Self {
            epoch_count: AtomicU64::new(0),
            signature: AtomicU64::new(0),
            window_start_ns: AtomicU64::new(0),
            state: Mutex::new(RepeatState::new()),
        }
    }

    fn try_suppress_fast(&self, key: u64, now_ns: u64) -> bool {
        let mut cur = self.epoch_count.load(Ordering::Acquire);
        let epoch = unpack_epoch(cur);
        if epoch == 0 || (epoch & 1) != 0 {
            return false;
        }

        let sig = self.signature.load(Ordering::Relaxed);
        let start_ns = self.window_start_ns.load(Ordering::Relaxed);
        if sig != key || now_ns.saturating_sub(start_ns) >= SUPPRESS_WINDOW_NS {
            return false;
        }

        loop {
            let next = pack(epoch, unpack_count(cur).saturating_add(1).min(COUNT_MASK));
            match self.epoch_count.compare_exchange_weak(
                cur,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(observed) if unpack_epoch(observed) == epoch => cur = observed,
                Err(_) => return false,
            }
        }
    }

    fn increment_in_epoch(&self, epoch: u32) {
        let mut cur = self.epoch_count.load(Ordering::Relaxed);
        loop {
            let next = pack(epoch, unpack_count(cur).saturating_add(1).min(COUNT_MASK));
            match self.epoch_count.compare_exchange_weak(
                cur,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return,
                Err(observed) => cur = observed,
            }
        }
    }

    pub(crate) fn check(
        &self,
        level: Level,
        category: &str,
        signature: u64,
        now_ns: u64,
    ) -> RepeatDecision {
        let key = signature.max(1);
        if self.try_suppress_fast(key, now_ns) {
            return RepeatDecision::Suppress;
        }

        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.epoch != 0
            && state.signature == key
            && now_ns.saturating_sub(state.window_start_ns) < SUPPRESS_WINDOW_NS
        {
            self.increment_in_epoch(state.epoch);
            return RepeatDecision::Suppress;
        }

        // Transition into an odd epoch first so concurrent fast-path readers either
        // observe the odd epoch or fail their epoch-matched CAS before key/window change.
        let closing_epoch = state.epoch.wrapping_add(1);
        let prev = self
            .epoch_count
            .swap(pack(closing_epoch, 0), Ordering::AcqRel);
        let count = if state.epoch != 0 {
            unpack_count(prev)
        } else {
            0
        };

        let summary = (count > 0).then_some(SuppressedSummary {
            level: state.level,
            category: state.category,
            category_len: state.category_len,
            count,
        });

        let new_epoch = match closing_epoch.wrapping_add(1) {
            0 => 2,
            next => next,
        };

        state.epoch = new_epoch;
        state.signature = key;
        state.window_start_ns = now_ns;
        state.level = level;
        state.set_category(category);

        self.signature.store(key, Ordering::Relaxed);
        self.window_start_ns.store(now_ns, Ordering::Relaxed);
        self.epoch_count
            .store(pack(new_epoch, 0), Ordering::Release);

        RepeatDecision::Emit(summary)
    }

    pub(crate) fn take_suppressed(&self) -> Option<SuppressedSummary> {
        if unpack_count(self.epoch_count.load(Ordering::Relaxed)) == 0 {
            return None;
        }

        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.epoch == 0 {
            return None;
        }

        let prev = self
            .epoch_count
            .swap(pack(state.epoch, 0), Ordering::AcqRel);
        let count = unpack_count(prev);
        (count > 0).then_some(SuppressedSummary {
            level: state.level,
            category: state.category,
            category_len: state.category_len,
            count,
        })
    }
}

struct FnvHash(u64);

impl FnvHash {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

impl fmt::Write for FnvHash {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.write_bytes(text.as_bytes());
        Ok(())
    }
}

pub(crate) fn hash_record(
    level: Level,
    category: &str,
    fields: fmt::Arguments<'_>,
    message: fmt::Arguments<'_>,
) -> u64 {
    let mut hasher = FnvHash::new();
    hasher.write_bytes(&[level as u8, 0xff]);
    hasher.write_bytes(category.as_bytes());
    hasher.write_bytes(&[0xff]);
    let _ok = hasher.write_fmt(fields).is_ok();
    hasher.write_bytes(&[0xff]);
    let _ok = hasher.write_fmt(message).is_ok();
    hasher.0
}

pub(crate) fn format_suppressed_line(
    component: &'static str,
    summary: SuppressedSummary,
    mono_ns: u64,
) -> String {
    let timestamp = crate::emit::wall();
    format!(
        "wall={}.{:09} mono_ns={} pid={} level={:?} component={} \
         category={} suppressed={} msg=repeated log messages suppressed\n",
        timestamp.as_secs(),
        timestamp.subsec_nanos(),
        mono_ns,
        std::process::id(),
        summary.level,
        component,
        summary.category(),
        summary.count,
    )
}

#[cfg(test)]
mod tests;
