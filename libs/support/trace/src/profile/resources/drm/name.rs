//! Interned DRM engine and region names keep ring rows small; the table is bounded and process-wide.
use super::Tag;
use std::sync::{Mutex, PoisonError};

const NAMES: usize = 64;

static TABLE: Mutex<([Tag; NAMES], usize)> = Mutex::new(([Tag::EMPTY; NAMES], 0));

/// One-byte handle to an interned name; zero is the empty name.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Name(u8);

impl Name {
    pub(super) fn intern(tag: Tag) -> Option<Self> {
        let mut table = TABLE.lock().unwrap_or_else(PoisonError::into_inner);
        let len = table.1;

        if let Some(index) = table.0[..len].iter().position(|known| *known == tag) {
            return Some(Self(index as u8 + 1));
        }

        if len == NAMES {
            return None;
        }

        table.0[len] = tag;
        table.1 += 1;
        Some(Self(len as u8 + 1))
    }

    pub(super) fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub(super) fn tag(self) -> Tag {
        let table = TABLE.lock().unwrap_or_else(PoisonError::into_inner);
        usize::from(self.0)
            .checked_sub(1)
            .map_or(Tag::EMPTY, |index| table.0[index])
    }
}
