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
                &[(Answer::Skip, "Skip (S)"), (Answer::Keep, "Keep both (K)")]
            }

            Self::Conflict { details, .. } if details.folders() => &[
                (Answer::Skip, "Skip (S)"),
                (Answer::Keep, "Keep both (K)"),
                (Answer::Merge, "Merge (M)"),
            ],
            Self::Conflict { .. } => &[
                (Answer::Skip, "Skip (S)"),
                (Answer::Keep, "Keep both (K)"),
                (Answer::Replace, "Replace (R)"),
            ],
            // Cancel first: the administrator action is never the default.
            Self::Error {
                elevate: Some(_), ..
            } => &[
                (Answer::Cancel, "Cancel"),
                (Answer::Retry, "Retry (R)"),
                (Answer::Skip, "Skip (S)"),
                (Answer::Elevate, "Delete with administrator rights"),
            ],
            Self::Error { history: true, .. } => {
                &[(Answer::Retry, "Retry (R)"), (Answer::Cancel, "Cancel")]
            }
            Self::Error { .. } => &[
                (Answer::Retry, "Retry (R)"),
                (Answer::Skip, "Skip (S)"),
                (Answer::Cancel, "Cancel"),
            ],
            Self::Delete(..) | Self::Elevate { .. } => &[],
        }
    }
}
