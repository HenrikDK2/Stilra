use stilra_ui::{Brush, Rect, TextEdit, text::Style, widgets::TextField};

use super::{Layout, tile};

/// Content and selection for a sign-in account picker.
///
/// ```
/// use stilra_app::lock_screen::sign_in::AccountsMenu;
/// let name = stilra_ui::TextEdit::default();
/// let menu = AccountsMenu::Manual { name: &name };
/// ```
pub enum AccountsMenu<'a> {
    List {
        labels: &'a [String],
        matches: &'a [usize],
        filter: &'a TextEdit,
        cursor: usize,
    },
    Manual {
        name: &'a TextEdit,
    },
}

/// Hit targets in the account picker.
///
/// ```
/// use stilra_app::lock_screen::sign_in::AccountAction;
/// let action = AccountAction::Other;
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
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
            Self::Manual { name } => {
                (!name.is_empty() && panel.other.contains(x, y)).then_some(AccountAction::Continue)
            }
        }
    }

    pub(super) fn paint(
        &self,
        brush: &mut Brush,
        layout: &Layout,
        focused: bool,
        pointer: Option<super::PointerPaint<'_>>,
    ) {
        let panel = Panel::new(layout);
        let theme = brush.theme;
        let label = Style::new(layout.px(16).max(10), 500);
        let tint = |brush: &mut Brush, bounds, action| {
            let amount =
                super::PointerPaint::amount_in(pointer, super::PointerTarget::Account(action));
            brush.tint(bounds, layout.px(8), theme.hover, amount);
        };

        brush.prefiltered_glass(panel.frame, layout.px(17), theme.popover, true);
        tile(brush, panel.back, layout.px(8), theme.card);
        tint(brush, panel.back, AccountAction::Back);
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
        let field = TextField::new(panel.input)
            .rounded(layout.px(8), panel.padding / 2)
            .style(label)
            .card();

        match self {
            Self::List {
                labels,
                matches,
                filter,
                cursor,
            } => {
                field
                    .placeholder("Type to filter accounts")
                    .paint(brush, filter, focused);

                for (index, row) in panel.rows(matches.len(), *cursor) {
                    let name = &labels[matches[index]];

                    if index == *cursor {
                        tile(brush, row, layout.px(8), theme.hover);
                        brush.painter.ring(row, layout.px(8), 1, theme.focus);
                    }

                    tint(brush, row, AccountAction::Select(matches[index]));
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
                tint(brush, panel.other, AccountAction::Other);

                if *cursor == matches.len() {
                    brush
                        .painter
                        .ring(panel.other, layout.px(8), 1, theme.focus);
                }

                brush.caption("Other user…", label, panel.other, theme.text1);
            }
            Self::Manual { name } => {
                field.placeholder("Username").paint(brush, name, focused);
                tile(brush, panel.other, layout.px(8), theme.card);

                if !name.is_empty() {
                    tint(brush, panel.other, AccountAction::Continue);
                }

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
