use super::{Menu, MenuRows, MenuStack, Rect, Scale, Text};
use std::hash::{DefaultHasher, Hash, Hasher};

impl MenuStack {
    /// Discard measurements after changing fonts. Scale and row changes are automatic.
    pub fn invalidate_layout(&mut self) {
        self.measured = None;
    }

    // Include the row eligibility used by hover as well as geometry. This avoids reshaping
    // text and allocating row copies during hover, selection and tint changes.
    fn layout_key(&self, rows: &impl MenuRows, scale: Scale) -> u64 {
        let mut key = DefaultHasher::new();
        scale.hash(&mut key);
        for (page, state) in self.pages.iter().enumerate() {
            let count = rows.count(page);
            count.hash(&mut key);
            if page < self.parents() {
                (state.anchor, state.view.scroll).hash(&mut key);
            }
            for index in 0..count {
                let item = rows.item(page, index);
                (
                    item.label,
                    item.enabled,
                    item.shortcut,
                    item.icon.is_some(),
                    item.is_submenu(),
                    item.section,
                    super::super::popup::height_of(item),
                )
                    .hash(&mut key);
            }
        }
        key.finish()
    }

    /// Lay the pages out left to right, each starting at its anchor row; returns the size.
    pub fn size(&mut self, text: &mut Text, scale: Scale, rows: &impl MenuRows) -> (i32, i32) {
        self.size_at(text, scale, rows, 0)
    }

    /// Like [Self::size], with the monotonic time for pointer tint on changed rows.
    pub fn size_at(
        &mut self,
        text: &mut Text,
        scale: Scale,
        rows: &impl MenuRows,
        now: u64,
    ) -> (i32, i32) {
        let key = self.layout_key(rows, scale);
        if let Some((previous, size)) = self.measured
            && previous == key
        {
            return size;
        }

        let (mut x, mut y, mut bottom) = (0, 0, 0);
        let parents = self.parents();

        for (index, page) in self.pages.iter_mut().enumerate() {
            let (width, height) =
                Menu::popup_size(text, scale, rows.count(index), |row| rows.item(index, row));
            page.bounds = Rect::new(x, y, width, height);
            bottom = bottom.max(page.bounds.bottom());
            x = page.bounds.right();
            if index < parents && page.anchor < rows.count(index) {
                let anchor = page
                    .view
                    .popup_row(page.bounds, page.anchor, |row| rows.item(index, row));
                y = anchor.y - Menu::POPUP_ROW_INSET;
            }
        }

        let size = (x, bottom);
        // Layout can change under a stationary pointer. Never carry a press
        // across a new mapping, or take focus back from keyboard navigation.
        if let Some(position) = self.position {
            for page in &mut self.pages {
                page.feedback.take_press();
            }
            self.hover(Some(position), rows, now);
        }
        self.measured = Some((key, size));

        size
    }
}
