//! Shared types for data-control selection protocols (`ext_data_control_v1`, `zwlr_data_control_v1`).

use super::super::primary_selection::PrimarySource;
use crate::handlers::*;
use std::{
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, Mutex},
};
use wayland_server::backend::ObjectId;

/// The mime types a data-control source announced before it was set.
#[derive(Default)]
pub(in crate::handlers::selection) struct SourceMimes(Mutex<Vec<String>>);

impl SourceMimes {
    pub(in crate::handlers::selection) fn add(&self, mime: String) {
        super::super::mimes::add(&mut lock(&self.0), mime);
    }

    pub(in crate::handlers::selection) fn has(&self, mime: &str) -> bool {
        lock(&self.0).iter().any(|offered| offered == mime)
    }

    pub(in crate::handlers::selection) fn list(&self) -> Vec<String> {
        lock(&self.0).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A data-control source of either protocol.
pub(crate) trait ControlSource: Send + Sync {
    fn id(&self) -> ObjectId;
    fn is_alive(&self) -> bool;
    fn authorized(&self) -> bool;
    fn mimes(&self) -> Vec<String>;

    /// Whether the source offers `mime`, without copying the list.
    fn offers(&self, mime: &str) -> bool {
        self.mimes().iter().any(|offered| offered == mime)
    }

    fn send(&self, mime: &str, fd: OwnedFd);
    fn cancel(&self);
}

/// Most pending X11 text write FDs queued at once; excess requests drop their FD.
pub(crate) const MAX_PENDING_WRITES: usize = 64;

/// What a data-control offer remembers: its owner, selection generation, and lane.
pub(in crate::handlers::selection) struct ControlOffer {
    pub(in crate::handlers::selection) owner: Owner,
    pub(in crate::handlers::selection) generation: u64,
    pub(in crate::handlers::selection) primary: bool,
}

impl ControlOffer {
    pub(in crate::handlers::selection) fn receive(
        &self,
        state: &mut State,
        mime: &str,
        fd: OwnedFd,
    ) {
        if state.session_lock.locked() {
            return;
        }
        let current = if self.primary {
            state.clipboard.primary.control_generation
        } else {
            state.clipboard.control_generation
        };
        if current == self.generation {
            self.owner.send(mime, fd, &mut state.clipboard.writes);
        }
    }
}

/// A data-control device of either protocol.
pub(crate) trait ControlDevice: Send + Sync {
    fn is_alive(&self) -> bool;
    fn same_client(&self, id: &ObjectId) -> bool;

    /// Offers the current selection, or announces that there is none.
    fn announce(&self, owner: Option<&Owner>, generation: u64);

    /// Offers the current primary selection, or announces that there is none. Ignored for
    /// devices of a protocol version without primary selection.
    fn announce_primary(&self, owner: Option<&Owner>, generation: u64);
}

/// Who holds the selection; offers keep the owner they were made for.
#[derive(Clone)]
pub(crate) enum Owner {
    Wl(wl_data_source::WlDataSource),
    Control(Arc<dyn ControlSource>),
    /// A `zwp_primary_selection_source_v1`.
    Primary(PrimarySource),
    /// Text copied in an X11 client.
    XText(Arc<[u8]>),
}

const TEXT_MIMES: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

impl Owner {
    pub(crate) fn mimes(&self) -> Vec<String> {
        match self {
            Self::Wl(source) => lock(super::super::dnd::source(source)).mimes.clone(),
            Self::Control(source) => source.mimes(),
            Self::Primary(source) => source
                .data::<Mutex<Vec<String>>>()
                .map(|mimes| lock(mimes).clone())
                .unwrap_or_default(),
            Self::XText(_) => TEXT_MIMES.map(str::to_owned).to_vec(),
        }
    }

    fn offers(&self, mime: &str) -> bool {
        match self {
            Self::Wl(source) => lock(super::super::dnd::source(source))
                .mimes
                .iter()
                .any(|offered| offered == mime),
            Self::Control(source) => source.offers(mime),
            Self::Primary(source) => source
                .data::<Mutex<Vec<String>>>()
                .is_some_and(|mimes| lock(mimes).iter().any(|offered| offered == mime)),
            Self::XText(_) => TEXT_MIMES.contains(&mime),
        }
    }

    /// Asks the owner to write `mime` into `fd`; ignored when it does not offer `mime`.
    pub(crate) fn send(
        &self,
        mime: &str,
        fd: OwnedFd,
        writes: &mut Vec<(std::fs::File, Arc<[u8]>)>,
    ) {
        if !self.offers(mime) {
            return;
        }

        match self {
            Self::Wl(source) if source.is_alive() => source.send(mime.to_owned(), fd.as_fd()),
            Self::Control(source) if source.is_alive() => source.send(mime, fd),
            Self::Primary(source) if source.is_alive() => source.send(mime.to_owned(), fd.as_fd()),
            Self::XText(text) => {
                if writes.len() < MAX_PENDING_WRITES {
                    writes.push((fd.into(), text.clone()));
                }
            }
            _ => {}
        }
    }
}
