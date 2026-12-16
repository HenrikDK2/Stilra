//! The one network popup that is open, if any.
use super::{Dialog, sharing};

// Both dialogs contain substantial editable state. Allocate only the active one.
#[derive(Default)]
pub(super) enum Active {
    #[default]
    Closed,
    Browse(Box<Dialog>),
    Sharing(Box<sharing::Sharing>),
}

impl Active {
    pub(super) fn browse(&self) -> Option<&Dialog> {
        match self {
            Self::Browse(dialog) => Some(dialog),
            _ => None,
        }
    }

    pub(super) fn browse_mut(&mut self) -> Option<&mut Dialog> {
        match self {
            Self::Browse(dialog) => Some(dialog),
            _ => None,
        }
    }

    pub(super) fn sharing(&self) -> Option<&sharing::Sharing> {
        match self {
            Self::Sharing(dialog) => Some(dialog),
            _ => None,
        }
    }

    pub(super) fn sharing_mut(&mut self) -> Option<&mut sharing::Sharing> {
        match self {
            Self::Sharing(dialog) => Some(dialog),
            _ => None,
        }
    }
}
