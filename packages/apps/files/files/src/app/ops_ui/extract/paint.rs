use stilra_app::ui::{Brush, Rect, interact::State, text::Style, widgets::Button};

use super::{Layout, Operations};

pub(in crate::app) fn paint_archiver_hint(brush: &mut Brush, hint: Rect) {
    brush.painter.fill(hint, 6, brush.theme.popover);
    brush.label_left(
        "Install libarchive (bsdtar)",
        Style::new(13, 450),
        Rect::new(hint.x + 8, hint.y, hint.width - 16, hint.height),
        brush.theme.text1,
    );
}

impl Operations {
    pub(in crate::app) fn picking_extract_folder(&self) -> bool {
        self.archive.edit.as_ref().is_some_and(|edit| edit.browsing)
    }

    pub(in crate::app::ops_ui) fn extract_overlay(&self) -> bool {
        self.archive
            .edit
            .as_ref()
            .is_some_and(|edit| !edit.browsing)
    }

    pub(in crate::app::ops_ui) fn paint_extract(&self, brush: &mut Brush, layout: Layout) {
        let Some(edit) = &self.archive.edit else {
            return;
        };

        if edit.browsing {
            for (area, label) in pick_buttons(layout).into_iter().zip(["Cancel", "Choose"]) {
                Button::new(area, label).paint(brush, State::default());
            }

            return;
        }

        let card = card(layout);
        brush.painter.fill(card, 12, brush.theme.popover);
        let line = |y| Rect::new(card.x + 14, card.y + y, card.width - 28, 28);
        brush.label_left(
            "Extract to folder",
            Style::new(16, 650),
            line(8),
            brush.theme.text1,
        );
        brush.label_left(
            &edit.parent.to_string_lossy(),
            Style::new(12, 450),
            line(36),
            brush.theme.text2,
        );
        brush.painter.fill(line(66), 6, brush.theme.focus);
        brush
            .painter
            .fill(line(66).inset(1), 5, brush.theme.popover);
        brush.label_left(
            edit.name.value(),
            Style::new(14, 500),
            line(66).inset(4),
            brush.theme.text1,
        );

        for (area, label) in edit_buttons(layout)
            .into_iter()
            .zip(["Cancel", "Browse", "Extract"])
        {
            Button::new(area, label).paint(brush, State::default());
        }
    }
}

fn card(layout: Layout) -> Rect {
    let list = layout.list.area();
    let width = (list.width - 16).clamp(1, 396);

    Rect::new(list.x + (list.width - width) / 2, list.y + 28, width, 144)
}

pub(super) fn edit_buttons(layout: Layout) -> [Rect; 3] {
    let card = card(layout);
    let width = (card.width - 32).max(0) / 3;

    std::array::from_fn(|index| {
        Rect::new(
            card.x + 8 + index as i32 * (width + 8),
            card.y + 103,
            width,
            32,
        )
    })
}

pub(super) fn pick_buttons(layout: Layout) -> [Rect; 2] {
    std::array::from_fn(|index| Rect::new(layout.header.width - 180 + index as i32 * 88, 6, 82, 30))
}
