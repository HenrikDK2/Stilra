//! Handlers that must not be inherited from a parent type.

use super::{MimeHandlers, association_files};
use crate::{Applications, DesktopEntry, application_dirs};

impl<'a> MimeHandlers<'a> {
    /// The default saved or declared for exactly `mime`, never for a parent type.
    pub(crate) fn exact_default(
        applications: &'a Applications,
        mime: &str,
    ) -> Option<&'a DesktopEntry> {
        let directories = application_dirs();
        let contents = association_files(&directories);

        Self::level(
            applications,
            &contents,
            mime,
            &DesktopEntry::available_for_file,
        )
        .default
    }
}
