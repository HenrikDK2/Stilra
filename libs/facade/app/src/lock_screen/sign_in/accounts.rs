use stilra_ui::{Brush, Rect, text::Style};

use super::{Layout, tile};

/// Content and selection for a sign-in account picker.
///
/// ```
/// use stilra_app::lock_screen::sign_in::AccountsMenu;
/// let menu = AccountsMenu::Manual { name: "" };
/// ```
pub enum AccountsMenu<'a> {
    List {
        labels: &'a [String],
        matches: &'a [usize],
        filter: &'a str,
        cursor: usize,
    },
    Manual {
        name: &'a str,
    },
}

/// Hit targets in the account picker.
///
/// ```
/// use stilra_app::lock_screen::sign_in::AccountAction;
/// let action = AccountAction::Other;
/// ```
pub enum AccountAction {
    Back,
    Select(usize),
    Other,
    Continue,
}

impl AccountsMenu<'_> {
    pub fn hit(&self, layout: &Layout, x: i32, y: i32) -> Option<AccountAction> {
        let panel = Panel::new(layout);

        if panel.back.contains(x, y) {
            return Some(AccountAction::Back);
        }

        match self {
            Self::List {
                matches, cursor, ..
            } => {
                if panel.other.contains(x, y) {
                    return Some(AccountAction::Other);
                }

                panel
                    .rows(matches.len(), *cursor)
                    .find_map(|(index, bounds)| {
                        bounds
                            .contains(x, y)
                            .then_some(AccountAction::Select(matches[index]))
                    })
            }
            Self::Manual { .. } => panel
                .other
                .contains(x, y)
                .then_some(AccountAction::Continue),
        }
    }

    pub(super) fn paint(&self, brush: &mut Brush, layout: &Layout) {
        let panel = Panel::new(layout);
        let theme = brush.theme;
        let label = Style::new(layout.px(16).max(10), 500);
        brush.prefiltered_glass(panel.frame, layout.px(17), theme.popover, true);
        tile(brush, panel.back, layout.px(8), theme.card);
        brush.caption("Back", label, panel.back, theme.text2);

        let heading = match self {
            Self::List { .. } => "Switch user",
            Self::Manual { .. } => "Other user",
        };

        brush.label_left(
            heading,
            Style::new(layout.px(19).max(11), 650),
            panel.title,
            theme.text1,
        );
        tile(brush, panel.input, layout.px(8), theme.card);

        match self {
            Self::List {
                labels,
                matches,
                filter,
                cursor,
            } => {
                let query = if filter.is_empty() {
                    "Type to filter accounts"
                } else {
                    filter
                };
                brush.label_left(
                    query,
                    label,
                    panel.input.inset(panel.padding / 2),
                    theme.text2,
                );

                for (index, row) in panel.rows(matches.len(), *cursor) {
                    let name = &labels[matches[index]];

                    if index == *cursor {
                        tile(brush, row, layout.px(8), theme.hover);
                        brush.painter.ring(row, layout.px(8), 1, theme.focus);
                    }

                    let side = row.height * 3 / 4;
                    let avatar = Rect::new(row.x + panel.padding / 2, row.y, side, row.height)
                        .place(side, side, 0.5, 0.5);
                    let mut initial = [0; 4];
                    let letter = name.chars().next().unwrap_or('?').encode_utf8(&mut initial);
                    brush.painter.fill(avatar, side / 2, theme.highlight);
                    brush.caption(letter, label, avatar, theme.text1);
                    let text = Rect::from_edges(
                        avatar.right() + panel.padding / 2,
                        row.y,
                        row.right(),
                        row.bottom(),
                    );
                    brush.label_left(name, label, text, theme.text1);
                }

                tile(brush, panel.other, layout.px(8), theme.card);

                if *cursor == matches.len() {
                    brush
                        .painter
                        .ring(panel.other, layout.px(8), 1, theme.focus);
                }

                brush.caption("Other user…", label, panel.other, theme.text1);
            }
            Self::Manual { name } => {
                let value = if name.is_empty() { "Username" } else { name };
                brush.label_left(
                    value,
                    label,
                    panel.input.inset(panel.padding / 2),
                    theme.text1,
                );
                brush.focus_ring(panel.input, layout.px(8));
                tile(brush, panel.other, layout.px(8), theme.card);
                brush.caption(
                    "Continue",
                    label,
                    panel.other,
                    if name.is_empty() {
                        theme.text3
                    } else {
                        theme.text1
                    },
                );
            }
        }
    }
}

struct Panel {
    frame: Rect,
    title: Rect,
    back: Rect,
    input: Rect,
    other: Rect,
    row: Rect,
    padding: i32,
}

impl Panel {
    fn new(layout: &Layout) -> Self {
        let frame = layout.card;
        let padding = layout.px(19);
        let inner = frame.inset(padding);
        let header = layout.px(32);
        let back = Rect::new(
            inner.right() - layout.px(65),
            inner.y,
            layout.px(65),
            header,
        );
        let title = Rect::from_edges(inner.x, inner.y, back.x, back.bottom());
        let input = Rect::new(
            inner.x,
            title.bottom() + layout.px(11),
            inner.width,
            layout.px(39),
        );
        let row = Rect::new(
            inner.x,
            input.bottom() + layout.px(12),
            inner.width,
            layout.px(43),
        );
        let other = Rect::new(
            inner.x,
            inner.bottom() - layout.px(34),
            inner.width,
            layout.px(34),
        );

        Self {
            frame,
            title,
            back,
            input,
            other,
            row,
            padding,
        }
    }

    fn rows(&self, count: usize, cursor: usize) -> impl Iterator<Item = (usize, Rect)> {
        let visible = count.min(4);
        let start = (cursor + 1).saturating_sub(visible).min(count - visible);
        let row = self.row;

        (0..visible).map(move |offset| (start + offset, row.offset(0, offset as i32 * row.height)))
    }
}
