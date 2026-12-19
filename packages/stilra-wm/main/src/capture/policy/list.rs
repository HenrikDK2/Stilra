//! Window lists that need the direct-capture consent.

use std::collections::HashMap;
use wayland_protocols::ext::foreign_toplevel_list::v1::server as foreign;
use wayland_protocols_wlr::foreign_toplevel::v1::server as wlr;
use wayland_server::{Resource, backend::ObjectId};

/// A toplevel list global resource.
pub(crate) type ExtList = foreign::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1;

/// A `zwlr_foreign_toplevel_manager_v1` resource.
pub(crate) type WlrList = wlr::zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1;

/// A window list of either protocol; both reveal titles and need the same consent.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum List {
    Ext(ExtList),
    Wlr(WlrList),
}

impl List {
    pub(crate) fn id(&self) -> ObjectId {
        match self {
            Self::Ext(list) => list.id(),
            Self::Wlr(list) => list.id(),
        }
    }

    pub(crate) fn is_alive(&self) -> bool {
        match self {
            Self::Ext(list) => list.is_alive(),
            Self::Wlr(list) => list.is_alive(),
        }
    }

    pub(crate) fn finish(&self) {
        if self.is_alive() {
            match self {
                Self::Ext(list) => list.finished(),
                Self::Wlr(list) => list.finished(),
            }
        }
    }
}

/// Hard cap on gated window lists tracked at once.
const MAX_GATED_LISTS: usize = 256;

/// Lists that stay empty until their client is allowed, indexed by `ObjectId` for O(1) checks.
#[derive(Default)]
pub(super) struct GatedLists {
    entries: HashMap<ObjectId, List>,
}

impl GatedLists {
    pub(super) fn gate(&mut self, list: List) -> bool {
        let id = list.id();
        if self.entries.contains_key(&id) {
            return true;
        }
        if self.entries.len() >= MAX_GATED_LISTS {
            self.forget_dead();
        }
        if self.entries.len() >= MAX_GATED_LISTS {
            return false;
        }
        self.entries.insert(id, list);
        true
    }

    pub(super) fn ungate(&mut self, list: &List) {
        self.entries.remove(&list.id());
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn forget_dead(&mut self) {
        self.entries.retain(|_, list| list.is_alive());
    }

    pub(super) fn allows(&self, list: &List) -> bool {
        self.entries.is_empty() || !self.entries.contains_key(&list.id())
    }
}
