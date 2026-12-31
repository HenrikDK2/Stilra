//! Active search state and saved folder snapshot.

use files_core::{Entries, Sort};

use crate::filter::Focus;

#[derive(Default)]
pub struct Search {
    pub local: Option<FolderView>,
    pub token: Option<u64>,
    pub started_ns: u64,
    pub sort: Option<Sort>,
    pub status: String,
}

pub struct FolderView {
    pub entries: Entries,
    pub focus: Focus,
    pub scroll: i32,
}

impl Search {
    #[inline]
    pub fn active(&self) -> bool {
        self.local.is_some()
    }

    #[inline]
    pub fn accepts(&self, token: u64) -> bool {
        self.token == Some(token)
    }

    #[inline]
    pub fn status_for<'a>(&'a self, status: &'a str) -> &'a str {
        if status.is_empty() {
            &self.status
        } else {
            status
        }
    }

    #[inline]
    pub fn folder_entries<'a>(&'a self, displayed: &'a Entries) -> &'a Entries {
        self.local
            .as_ref()
            .map_or(displayed, |local| &local.entries)
    }
}
