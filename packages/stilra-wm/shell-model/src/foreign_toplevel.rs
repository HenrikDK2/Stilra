//! The toplevel lists clients subscribed to and what each was last told. The
//! compositor announces and updates them.

use std::collections::BTreeMap;
use wayland_protocols::ext::foreign_toplevel_list::v1::server::{
    ext_foreign_toplevel_handle_v1 as ext_handle, ext_foreign_toplevel_list_v1 as ext_list,
};
use wayland_protocols_wlr::foreign_toplevel::v1::server::{
    zwlr_foreign_toplevel_handle_v1 as wlr_handle, zwlr_foreign_toplevel_manager_v1 as wlr_list,
};
use wayland_server::{Resource, protocol::wl_output::WlOutput};

/// Surface id and map generation.
pub type Key = (u32, u64);
pub type ExtHandle = ext_handle::ExtForeignToplevelHandleV1;
pub type WlrHandle = wlr_handle::ZwlrForeignToplevelHandleV1;

pub enum Manager {
    Ext(ext_list::ExtForeignToplevelListV1),
    Wlr(wlr_list::ZwlrForeignToplevelManagerV1),
}

impl Manager {
    #[inline]
    pub fn alive(&self) -> bool {
        match self {
            Self::Ext(list) => list.is_alive(),
            Self::Wlr(list) => list.is_alive(),
        }
    }
}

pub enum Handle {
    Ext(ExtHandle),
    Wlr(WlrHandle),
}

#[derive(Default)]
pub struct Lists {
    pub subscriptions: Vec<Subscription>,
    pub dirty: bool,
}

impl Lists {
    #[inline]
    pub fn changed(&mut self) {
        self.dirty = true;
    }
}

pub struct Subscription {
    pub manager: Manager,
    pub stopped: bool,
    pub entries: BTreeMap<Key, Entry>,
}

pub struct Entry {
    pub handle: Handle,
    pub title: String,
    pub app_id: String,
    pub states: u8,
    pub outputs: Vec<WlOutput>,
    pub parent: Option<Key>,
    pub initial: bool,
}

impl Entry {
    pub fn new(handle: Handle) -> Self {
        Self {
            handle,
            title: String::new(),
            app_id: String::new(),
            states: 0,
            outputs: Vec::new(),
            parent: None,
            initial: true,
        }
    }

    pub fn wlr(&self) -> Option<&WlrHandle> {
        match &self.handle {
            Handle::Wlr(handle) if handle.is_alive() => Some(handle),
            _ => None,
        }
    }

    pub fn alive(&self) -> bool {
        match &self.handle {
            Handle::Ext(h) => h.is_alive(),
            Handle::Wlr(h) => h.is_alive(),
        }
    }

    pub fn close(&self) {
        if self.alive() {
            match &self.handle {
                Handle::Ext(h) => h.closed(),
                Handle::Wlr(h) => h.closed(),
            }
        }
    }
}
