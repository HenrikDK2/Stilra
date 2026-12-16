//! Answer buttons offered by each dialog.

use files_ops::fileops::Answer;

use super::Dialog;

impl Dialog {
    pub(super) fn choices(&self) -> &'static [(Answer, &'static str)] {
        match self {
            Self::LargeExtract { .. } => {
                &[(Answer::Cancel, "Cancel"), (Answer::Proceed, "Extract")]
            }
            Self::Conflict { details, .. }
                if details.same_file || (!details.replace_allowed && !details.folders()) =>
            {
                &[(Answer::Skip, "Skip"), (Answer::Keep, "Keep both")]
            }

            Self::Conflict { details, .. } if details.folders() => &[
                (Answer::Skip, "Skip"),
                (Answer::Keep, "Keep both"),
                (Answer::Merge, "Merge"),
            ],
            Self::Conflict { .. } => &[
                (Answer::Skip, "Skip"),
                (Answer::Keep, "Keep both"),
                (Answer::Replace, "Replace"),
            ],
            // Cancel first: the administrator action is never the default.
            Self::Error {
                elevate: Some(_), ..
            } => &[
                (Answer::Cancel, "Cancel"),
                (Answer::Retry, "Retry"),
                (Answer::Skip, "Skip"),
                (Answer::Elevate, "Delete with administrator rights"),
            ],
            // Dismissive answers lead, the primary trails; Retry keeps default focus.
            Self::Error { history: true, .. } => {
                &[(Answer::Cancel, "Cancel"), (Answer::Retry, "Retry")]
            }
            Self::Error { .. } => &[
                (Answer::Cancel, "Cancel"),
                (Answer::Skip, "Skip"),
                (Answer::Retry, "Retry"),
            ],
            Self::Launcher(..) | Self::Run(..) | Self::Delete(..) | Self::Elevate { .. } => &[],
        }
    }
}
