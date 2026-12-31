//! Clipboard, drag-and-drop hit-testing, and Wayland data-transfer state for file operations.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod drag;
pub mod target;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use files_ops::fileops::{Kind, clipboard::CutToken};
use stilra_app::{
    text_field::TextMime,
    wl::wayland_client::{
        Proxy,
        protocol::{
            wl_data_device_manager::DndAction, wl_data_offer::WlDataOffer,
            wl_data_source::WlDataSource,
        },
    },
};

pub use drag::{ActiveDrag, Press};
pub use target::{Hit, SCROLL_NS, SPRING_NS, Target, list_or_chrome_drop_hit};

pub const URI_LIST: &str = "text/uri-list";
pub const GNOME_FILES: &str = "x-special/gnome-copied-files";
pub const ACTIONS: DndAction = DndAction::Copy.union(DndAction::Move);

pub enum Payload {
    Files { uris: Arc<[u8]>, gnome: Arc<[u8]> },
    Text(Arc<[u8]>),
}

pub enum Incoming {
    Text(u64),
    Paste {
        ticket: u64,
        folder: PathBuf,
        gnome: bool,
        token: Option<CutToken>,
        owner: Option<WlDataSource>,
    },
    Drop {
        folder: PathBuf,
        kind: Kind,
        offer: WlDataOffer,
    },
}

pub struct Hover {
    pub offer: WlDataOffer,
    pub serial: u32,
    pub at: (i32, i32),
    pub accepted: Option<bool>,
    pub actions: Option<(DndAction, DndAction)>,
    pub target: Option<Target>,
    pub scroll_due: Option<u64>,
}

#[derive(Default)]
pub struct Offer {
    pub uri_list: bool,
    pub gnome: bool,
    pub token: Option<CutToken>,
    pub action: Option<DndAction>,
    pub text: Option<TextMime>,
}

fn offer_data(offer: &WlDataOffer) -> Option<std::sync::MutexGuard<'_, Offer>> {
    offer
        .data::<Mutex<Offer>>()
        .map(|lock| lock.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn cut_token(offer: &WlDataOffer) -> Option<CutToken> {
    offer_data(offer)?.token
}

pub fn text_mime(offer: &WlDataOffer) -> Option<TextMime> {
    offer_data(offer)?.text
}

pub fn action(offer: &WlDataOffer) -> Option<DndAction> {
    offer_data(offer)?
        .action
        .filter(|action| !action.is_empty())
}

pub fn has(offer: &WlDataOffer, mime: &str) -> bool {
    let Some(data) = offer_data(offer) else {
        return false;
    };

    match mime {
        URI_LIST => data.uri_list,
        GNOME_FILES => data.gnome,
        _ => false,
    }
}
