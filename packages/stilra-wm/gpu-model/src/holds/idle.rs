//! The lists the idle-import checks compare against.
use super::{Held, Rect};
use std::collections::{HashMap, HashSet};
use stilra_sys_dmabuf::shm_dmabuf::Pending;
use wayland_server::Resource;
use wayland_server::backend::ObjectId;

/// Lists the idle-import checks refill each frame, kept for their storage.
#[derive(Default)]
pub(super) struct IdleScratch {
    /// Surfaces on screen, ascending.
    pub(super) shown: Vec<u32>,
    /// Buffers the pending holds pin.
    pub(super) held: HashSet<ObjectId>,
}

impl IdleScratch {
    pub(super) fn refill(
        &mut self,
        shown: impl FnOnce(&mut Vec<u32>),
        pending: &HashMap<u32, Pending<Held, Rect>>,
    ) {
        self.shown.clear();
        shown(&mut self.shown);
        self.held.clear();
        self.held.extend(held_ids(pending));
    }
}

/// The buffers the pending holds pin.
fn held_ids(pending: &HashMap<u32, Pending<Held, Rect>>) -> impl Iterator<Item = ObjectId> + '_ {
    pending
        .values()
        .filter_map(|hold| hold.held().map(|held| held.attachment.buffer().id()))
}
