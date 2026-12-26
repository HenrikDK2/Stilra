use crate::{
    Rect, Rgba, TextEdit,
    interact::State,
    text::Style,
    widgets::{Avatar, Brush, Button, Kind, TextField},
};

use super::Layout;

/// Label of the account choice that signs in as someone not listed.
pub const OTHER_USER: &str = "Other user";

/// Bordered tile of `fill` with an eased hover tint, painted in the usual button order.
fn tile(brush: &mut Brush, bounds: Rect, radius: i32, fill: Rgba, tint: f32) {
    let button = Button::new(bounds, "")
        .kind(Kind::Secondary)
        .radius(radius)
        .fill(fill)
        .eased_tint(tint);
    button.backdrop(brush, State::default());
    button.hover(brush, State::default());
}

/// Content and selection for a sign-in account picker.
///
/// ```
/// use stilra_ui_dialogs::widgets::sign_in::AccountsMenu;
/// let name = stilra_ui_dialogs::TextEdit::default();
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
/// use stilra_ui_dialogs::widgets::sign_in::AccountAction;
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

    pub(super) fn paint<O: Copy + Eq>(
        &self,
        brush: &mut Brush,
        layout: &Layout,
        focused: bool,
        pointer: Option<super::PointerPaint<'_, O>>,
    ) {
        let panel = Panel::new(layout);
        let theme = brush.theme;
        let label = Style::new(layout.px(16).max(10), 400);
        let amount =
            |action| super::PointerPaint::amount_in(pointer, super::PointerTarget::Account(action));

        brush.prefiltered_glass(panel.frame, layout.px(17), theme.popover, true);
        let back = amount(AccountAction::Back);
        tile(brush, panel.back, layout.px(8), theme.card, back);
        brush.caption("Back", label, panel.back, theme.text2);

        let heading = match self {
            Self::List { .. } => "Switch user",
            Self::Manual { .. } => OTHER_USER,
        };

        brush.label_left(
            heading,
            Style::new(layout.px(19).max(11), 400),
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
                        brush.frame(row, layout.px(8), theme.hover, Some(theme.border));
                        brush.painter.ring(row, layout.px(8), 1, theme.focus);
                    }

                    let hover = amount(AccountAction::Select(matches[index]));
                    brush.tint(row, layout.px(8), theme.hover, hover);
                    let side = row.height * 3 / 4;
                    let avatar = Rect::new(row.x + panel.padding / 2, row.y, side, row.height)
                        .place(side, side, 0.5, 0.5);
                    Avatar::new(avatar).paint_initial(brush, name, label);
                    let text = Rect::from_edges(
                        avatar.right() + panel.padding / 2,
                        row.y,
                        row.right(),
                        row.bottom(),
                    );
                    brush.label_left(name, label, text, theme.text1);
                }

                let other = amount(AccountAction::Other);
                tile(brush, panel.other, layout.px(8), theme.card, other);

                if *cursor == matches.len() {
                    brush
                        .painter
                        .ring(panel.other, layout.px(8), 1, theme.focus);
                }

                brush.caption(OTHER_USER, label, panel.other, theme.text1);
            }
            Self::Manual { name } => {
                field.placeholder("Username").paint(brush, name, focused);

                let proceed = if name.is_empty() {
                    0.0
                } else {
                    amount(AccountAction::Continue)
                };
                tile(brush, panel.other, layout.px(8), theme.card, proceed);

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
