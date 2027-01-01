//! A consent dialog the portal has not answered, and what waits for it.

use crate::{Source, share::Share};
use stilra_protocols::server::share::{
    wm_share_consent_v1::WmShareConsentV1, wm_share_v1::SourceKind,
};
use wayland_server::Client;
use wm_capture::policy::{Grant, List, Policy};

/// What waits for an answer.
pub enum Held {
    Session(u32),
    List(List),
}

/// One consent dialog: every session and list of one client waiting on it.
pub struct Pending {
    pub consent: WmShareConsentV1,
    pub client: Client,
    pub exe: String,
    /// What the dialog authorizes, independent of its display label.
    pub permission: Permission,
    pub sessions: Vec<u32>,
    pub lists: Vec<List>,
}

/// Most gated lists tracked per consent dialog.
pub const MAX_PENDING_LISTS: usize = 32;

impl Pending {
    pub fn add(&mut self, held: Held) -> bool {
        match held {
            Held::Session(id) => {
                self.sessions.push(id);
                true
            }
            Held::List(list) => {
                if self.lists.iter().any(|existing| existing == &list) {
                    return true;
                }
                if self.lists.len() >= MAX_PENDING_LISTS {
                    return false;
                }
                self.lists.push(list);
                true
            }
        }
    }
}

/// A capture source or independent permission named by a consent dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Source(Source),
    Cursor,
    List,
}

impl Permission {
    /// What answering this dialog may allow beyond the held requests.
    pub fn grant(self) -> Grant {
        match self {
            Self::Source(_) => Grant::Capture,
            Self::Cursor => Grant::Cursor,
            Self::List => Grant::List,
        }
    }
}

/// The permission being requested and its display label.
pub struct Subject<'a> {
    pub permission: Permission,
    pub kind: SourceKind,
    pub label: &'a str,
}

/// Who may capture the screen: the owner's choices and the open share pickers.
pub struct Consent {
    pub share: Share,
    pub policy: Policy,
    /// Direct clients whose dialog the portal has not answered.
    pub pending: Vec<Pending>,
}

impl Consent {
    pub fn new(policy: Policy) -> Self {
        Self {
            share: Default::default(),
            policy,
            pending: Vec::new(),
        }
    }
}
