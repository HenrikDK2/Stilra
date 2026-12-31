//! The one network popup that is open, if any.
use super::Dialog;
use files_sharing_ui::Sharing;

// Both dialogs contain substantial editable state. Allocate only the active one.
#[derive(Default)]
pub enum Active {
    #[default]
    Closed,
    Browse(Box<Dialog>),
    Sharing(Box<Sharing>),
}

impl Active {
    pub fn browse(&self) -> Option<&Dialog> {
        match self {
            Self::Browse(dialog) => Some(dialog),
            _ => None,
        }
    }

    pub fn browse_mut(&mut self) -> Option<&mut Dialog> {
        match self {
            Self::Browse(dialog) => Some(dialog),
            _ => None,
        }
    }

    pub fn sharing(&self) -> Option<&Sharing> {
        match self {
            Self::Sharing(dialog) => Some(dialog),
            _ => None,
        }
    }

    pub fn sharing_mut(&mut self) -> Option<&mut Sharing> {
        match self {
            Self::Sharing(dialog) => Some(dialog),
            _ => None,
        }
    }
}
