//! Shared types for data-control selection protocols (`ext_data_control_v1`, `zwlr_data_control_v1`).

use crate::clipboard::source as wl_source;
use crate::user_data::Data;
use std::{
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, Mutex},
};
use wayland_server::Resource;
use wm_seat_model::mimes;
pub(crate) use wm_shell_model::data_control::accept_control_device;
use wm_shell_model::selection::{MAX_PENDING_WRITES, Owner};
use wm_state::State;

/// The mime types a data-control source announced before it was set.
#[derive(Default)]
pub struct SourceMimes(Mutex<Vec<String>>);

unbound!(SourceMimes);

impl SourceMimes {
    pub fn add(&self, mime: String) {
        mimes::add(&mut lock(&self.0), mime);
    }

    pub fn has(&self, mime: &str) -> bool {
        lock(&self.0).iter().any(|offered| offered == mime)
    }

    pub fn list(&self) -> Vec<String> {
        lock(&self.0).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What a data-control offer remembers: its owner, selection generation, and lane.
pub struct ControlOffer {
    pub owner: Owner,
    pub generation: u64,
    pub primary: bool,
}

unbound!(ControlOffer);

impl ControlOffer {
    pub fn receive(&self, state: &mut State, mime: &str, fd: OwnedFd) {
        if state.session.lock.locked() {
            return;
        }
        let current = if self.primary {
            state.selection.clipboard.primary.control_generation
        } else {
            state.selection.clipboard.control_generation
        };
        if current == self.generation {
            self.owner
                .send(mime, fd, &mut state.selection.clipboard.writes);
        }
    }
}

const TEXT_MIMES: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

/// What an owner offers, read from the user data of its source.
pub trait OwnerData {
    fn mimes(&self) -> Vec<String>;
    fn offers(&self, mime: &str) -> bool;
    /// Asks the owner to write `mime` into `fd`; ignored when it does not offer `mime`.
    fn send(&self, mime: &str, fd: OwnedFd, writes: &mut Vec<(std::fs::File, Arc<[u8]>)>);
}

impl OwnerData for Owner {
    fn mimes(&self) -> Vec<String> {
        match self {
            Self::Wl(source) => lock(wl_source(source)).mimes.clone(),
            Self::Control(source) => source.mimes(),
            Self::Primary(source) => source
                .data::<Data<Mutex<Vec<String>>>>()
                .map(|mimes| lock(mimes).clone())
                .unwrap_or_default(),
            Self::XText(_) => TEXT_MIMES.map(str::to_owned).to_vec(),
        }
    }

    fn offers(&self, mime: &str) -> bool {
        match self {
            Self::Wl(source) => lock(wl_source(source))
                .mimes
                .iter()
                .any(|offered| offered == mime),
            Self::Control(source) => source.offers(mime),
            Self::Primary(source) => source
                .data::<Data<Mutex<Vec<String>>>>()
                .is_some_and(|mimes| lock(mimes).iter().any(|offered| offered == mime)),
            Self::XText(_) => TEXT_MIMES.contains(&mime),
        }
    }

    /// Asks the owner to write `mime` into `fd`; ignored when it does not offer `mime`.
    fn send(&self, mime: &str, fd: OwnedFd, writes: &mut Vec<(std::fs::File, Arc<[u8]>)>) {
        if !self.offers(mime) {
            return;
        }

        match self {
            Self::Wl(source) if source.is_alive() => source.send(mime.to_owned(), fd.as_fd()),
            Self::Control(source) if source.is_alive() => source.send(mime, fd),
            Self::Primary(source) if source.is_alive() => source.send(mime.to_owned(), fd.as_fd()),
            Self::XText(text) if writes.len() < MAX_PENDING_WRITES => {
                writes.push((fd.into(), text.clone()));
            }
            _ => {}
        }
    }
}
