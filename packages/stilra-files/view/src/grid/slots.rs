//! One cancellation token per lane. Only the matching acknowledgement can
//! retire a job, even if it completed before observing cancellation.
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Default)]
struct Slot {
    issued: u64,
    active: Arc<AtomicU64>,
    wanted: bool,
}

impl Slot {
    fn cancel(&self) {
        self.active.store(0, Ordering::Relaxed);
    }

    fn current(&self) -> bool {
        self.issued != 0 && self.active.load(Ordering::Relaxed) == self.issued
    }
}

#[derive(Default)]
pub struct Slots(Vec<Slot>);

impl Slots {
    pub fn issue(&mut self, index: usize) -> (u64, Arc<AtomicU64>) {
        if self.0.len() <= index {
            self.0.resize_with(index + 1, Slot::default);
        }
        let slot = &mut self.0[index];
        slot.issued = slot.issued.wrapping_add(1).max(1);
        slot.active.store(slot.issued, Ordering::Relaxed);
        slot.wanted = true;
        (slot.issued, slot.active.clone())
    }

    pub fn matches(&self, index: usize, token: u64) -> bool {
        self.0.get(index).is_some_and(|slot| slot.issued == token)
    }

    pub fn current(&self, index: usize) -> bool {
        self.0.get(index).is_some_and(Slot::current)
    }

    pub fn begin(&mut self) {
        for slot in &mut self.0 {
            slot.wanted = false;
        }
    }

    pub fn want(&mut self, index: usize) -> bool {
        let slot = &mut self.0[index];
        slot.wanted = slot.current();
        slot.wanted
    }

    pub fn cancel_unwanted(&self) {
        for slot in &self.0 {
            if !slot.wanted {
                slot.cancel();
            }
        }
    }

    pub fn cancel_all(&self) {
        for slot in &self.0 {
            slot.cancel();
        }
    }
}

#[cfg(test)]
mod tests;
