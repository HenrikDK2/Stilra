pub mod choices;
pub mod confirm;
mod conflict;
mod human;
pub mod modal;
pub mod paint;
pub mod pointer;
mod ring;
#[cfg(test)]
mod tests;

pub use modal::{Layer, checkbox};
pub use paint::Overlay;
pub use pointer::Target;

use std::path::PathBuf;

use files_ops::fileops::{Answer, Details, Job, Kind, Stamp};
use stilra_app::ui::{
    IconKind, Rect,
    widgets::{ConfirmDialog, Decision, Modal},
};

use super::{Layout, Operations};

pub enum Dialog {
    LargeExtract {
        focus: usize,
    },
    Launcher(Box<files_ops::launcher::Launcher>, ConfirmDialog),
    /// Running a program that is not an installed application.
    Run(PathBuf, Stamp, ConfirmDialog),
    Delete(Kind, Box<Job>, ConfirmDialog),
    Conflict {
        details: Box<Details>,
        all: bool,
        focus: usize,
    },
    Error {
        /// Plain-language summary; `message` is the raw path and system text.
        human: String,
        message: String,
        history: bool,
        focus: usize,
        /// The failed job's kind when administrator rights can finish it.
        elevate: Option<Kind>,
        /// Batch the job's remaining permission errors into one prompt.
        all: bool,
    },
    /// Second confirmation before an elevated permanent delete.
    Elevate {
        batch: bool,
        count: usize,
        confirm: ConfirmDialog,
    },
}

impl Dialog {
    pub fn large_extract() -> Self {
        Self::LargeExtract { focus: 0 }
    }

    pub fn delete(paths: Box<Job>) -> Self {
        Self::Delete(
            Kind::Delete,
            paths,
            ConfirmDialog::new()
                .icon(IconKind::Trash)
                .primary_label(confirm::PERMANENT)
                .destructive(),
        )
    }

    pub fn empty_trash() -> Self {
        Self::Delete(
            Kind::EmptyTrash,
            Box::new(Job::new(Kind::EmptyTrash, Vec::new(), None)),
            ConfirmDialog::new().icon(IconKind::Trash).destructive(),
        )
    }

    pub fn conflict(details: Box<Details>) -> Self {
        let focus = if details.replace_allowed
            && !details.folders()
            && !details.type_mismatch()
            && !details.same_file
            && details.newer()
        {
            2
        } else {
            0
        };

        Self::Conflict {
            details,
            all: false,
            focus,
        }
    }

    pub fn all(&self) -> Option<bool> {
        match self {
            Self::Conflict {
                all: true, details, ..
            } if !details.type_mismatch() => Some(details.folders()),
            _ => None,
        }
    }

    pub fn focus(&mut self, offset: isize) {
        let len = self.choices().len();

        if let Self::Conflict { focus, .. }
        | Self::Error { focus, .. }
        | Self::LargeExtract { focus } = self
        {
            *focus = (*focus as isize + offset).rem_euclid(len as isize) as usize;
        }
    }

    pub fn selected(&self) -> Option<Answer> {
        match self {
            Self::Conflict { focus, .. }
            | Self::Error { focus, .. }
            | Self::LargeExtract { focus } => Some(self.choices()[*focus].0),
            Self::Launcher(..) | Self::Run(..) | Self::Delete(..) | Self::Elevate { .. } => None,
        }
    }
}

pub fn sheet(layout: Layout) -> Rect {
    Modal::centered(layout.dialog, 600, 210)
}
