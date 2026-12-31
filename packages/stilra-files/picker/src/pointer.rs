use std::path::{Path, PathBuf};

use files_core::Kind;

use crate::{Picker, PointerTarget, Rect, Target, save::Save};

impl Picker {
    pub fn has_selection(
        &self,
        entries: &files_core::Entries,
        filter: &files_view::filter::Filter,
        hidden: bool,
    ) -> bool {
        entries.selection().any(|id| {
            let (Some(name), Some(kind)) = (entries.name(id), entries.kind(id)) else {
                return false;
            };
            if !hidden && name.as_encoded_bytes().starts_with(b".") || !filter.matches(name) {
                return false;
            }

            if self.mode().directories_only() {
                matches!(kind, Kind::Directory | Kind::Link)
            } else {
                matches!(kind, Kind::File | Kind::Link) && self.accepts(Path::new(name))
            }
        })
    }

    pub fn page_filter(&mut self, notches: f64, pixels: f64, stop: bool) -> bool {
        let (Some(focus), Some((_, dropdown))) = (self.menu, self.dropdown) else {
            return false;
        };
        self.page_scroll += if notches != 0. { notches } else { pixels / 48. };
        let pages = self.page_scroll.trunc() as i32;
        if pages != 0 {
            self.menu = Some(dropdown.page(focus, pages));
        }
        self.page_scroll = if stop { 0. } else { self.page_scroll.fract() };
        true
    }

    pub fn checked(
        &mut self,
        closed: &mut bool,
        generation: u64,
        selection: &[PathBuf],
        result: std::io::Result<Vec<PathBuf>>,
    ) -> std::io::Result<()> {
        if let Some(check) = self.checking.take()
            && !*closed
            && check.generation == generation
            && check.filter == self.filter
            && check.selection == selection
        {
            self.finish(closed, result?);
        }
        Ok(())
    }

    pub fn finish(&mut self, closed: &mut bool, paths: Vec<PathBuf>) {
        if !*closed && !paths.is_empty() {
            self.result = paths;
            *closed = true;
        }
    }

    pub fn pointer_target(
        &self,
        footer: Rect,
        x: i32,
        y: i32,
        enabled: impl FnOnce() -> bool,
    ) -> PointerTarget {
        if let Some(save) = self.save.as_ref().filter(|save| save.replacing()) {
            return PointerTarget::Captured(save.replace_button(x, y).map(Target::Replace));
        }

        if let Some((area, dropdown)) = self.dropdown {
            if let Some(focus) = self.menu {
                if let Some((delta, _)) = dropdown
                    .page_buttons(focus)
                    .find(|(_, area)| area.contains(x, y))
                {
                    return PointerTarget::Captured(Some(Target::Page(delta)));
                }
                return PointerTarget::Captured(
                    dropdown
                        .options(focus)
                        .find(|(_, row)| row.contains(x, y))
                        .map(|(index, _)| Target::Option(index)),
                );
            }

            if area.contains(x, y) {
                return PointerTarget::Captured(Some(Target::Filter));
            }
        }

        if !footer.contains(x, y) {
            return PointerTarget::Outside;
        }

        if self.save.is_some() && Save::field(footer).contains(x, y) {
            return PointerTarget::Text;
        }

        PointerTarget::Captured(
            self.buttons
                .iter()
                .position(|button| button.contains(x, y))
                .filter(|&index| index == 0 || enabled())
                .map(Target::Footer),
        )
    }
}
