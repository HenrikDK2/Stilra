use files_ops::properties::Checksum;
use stilra_app::ui::widgets::{Brush, SettingsGroup};

use super::Page;
use crate::app::properties::{State, copy::Field};

pub(in super::super) const ALGORITHMS: [(&str, Checksum); 2] =
    [("SHA-256", Checksum::Sha256), ("MD5", Checksum::Md5)];

impl State {
    /// Details lists checksums for one regular file and any media metadata.
    pub(in super::super) fn details_visible(&self) -> bool {
        self.entry().is_some_and(|entry| entry.regular) || self.media_rows().next().is_some()
    }

    pub(in super::super) fn details_height(&self) -> i32 {
        let page = Page(stilra_app::ui::Rect::new(0, 0, 0, 0));

        if let Some(group) = self.checksum_group(page) {
            return group.row(ALGORITHMS.len() - 1).bottom();
        }

        let media = self.media_rows().count();

        if media == 0 {
            0
        } else {
            page.group(0, media).height()
        }
    }

    fn media_rows(&self) -> impl Iterator<Item = (&str, &str)> {
        self.data
            .iter()
            .flat_map(|data| &data.details)
            .filter_map(|line| line.split_once("  "))
            .take(6)
    }

    pub(in super::super) fn checksum_group(&self, page: Page) -> Option<SettingsGroup> {
        if !self.entry()?.regular {
            return None;
        }

        let count = self.media_rows().count();

        let offset = if count == 0 {
            0
        } else {
            page.group(0, count).height() + 16
        };

        Some(page.group(offset, ALGORITHMS.len()))
    }

    pub(super) fn details(&self, brush: &mut Brush, page: Page) {
        let media = page.group(0, self.media_rows().count());
        media.paint(brush, "Media");

        for (index, (label, value)) in self.media_rows().enumerate() {
            self.property(
                brush,
                Field::Media(index),
                media.property(index, label, value, index),
            );
        }

        if let Some(group) = self.checksum_group(page) {
            group.paint(brush, "Checksums");

            for (index, (name, _)) in ALGORITHMS.into_iter().enumerate() {
                if self.checksum_pending == Some(index) {
                    group.value(brush, index, name, "Calculating…", None);
                } else if let Some(value) = &self.checksums[index] {
                    self.property(
                        brush,
                        Field::Checksum(index),
                        group.property(index, name, value, 6 + index),
                    );
                } else {
                    group
                        .pointer_tint(self.tint(super::Target::Calculate(index)))
                        .value(brush, index, name, "", Some("Calculate"));
                }
            }
        }
    }
}
