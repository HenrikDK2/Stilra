use super::*;

fn exercise_root(stack: MenuStack, view: Menu) {
    let bounds = Rect::new(8, 12, 160, 96);
    assert_eq!(stack.top().view.content_height(2), view.content_height(2));
    let mut stack = stack.bounded(bounds);
    assert_eq!(stack.feedbacks().count(), 1);
    assert_eq!(stack.parents(), 0);

    stack.open(2, Menu::popup());
    stack.hover_page(Some(0));
    assert!(stack.shows(2));
    assert_eq!(stack.close_over(), Some(0));
    assert_eq!(stack.top().bounds, bounds);
    assert_eq!(stack.parents(), 0);

    stack.replace(Menu::popup());
    stack.open(0, Menu::popup());
    stack.truncate_parents(0);
    assert_eq!(stack.feedbacks().count(), 1);
    assert_eq!(stack.active(), 0);
    assert_eq!(stack.hit(), None);
}

#[test]
fn default_stack_starts_with_a_popup_root() {
    exercise_root(MenuStack::default(), Menu::popup());
}

#[test]
fn explicit_stack_keeps_the_supplied_root() {
    exercise_root(MenuStack::new(Menu::default()), Menu::default());
}

struct Rows(&'static [&'static str]);

impl MenuRows for Rows {
    fn count(&self, _: usize) -> usize {
        self.0.len()
    }

    fn item(&self, _: usize, row: usize) -> PopupItem<'_> {
        PopupItem::new(self.0[row])
    }
}

#[test]
fn empty_root_measures_without_requesting_a_row() {
    let mut text = Text::new("Inter", "monospace");
    let mut stack = MenuStack::default();
    let size = stack.size(&mut text, Scale::ONE, &Rows(&[]));
    assert_eq!(
        size,
        Menu::popup_size(&mut text, Scale::ONE, 0, |_| unreachable!())
    );
}

#[test]
fn only_open_children_use_their_parent_anchor() {
    let mut text = Text::new("Inter", "monospace");
    let mut stack = MenuStack::default();
    let rows = Rows(&["One", "Two", "Three"]);
    stack.open(2, Menu::popup());
    stack.size(&mut text, Scale::ONE, &rows);
    let parent = stack.page(0);
    let row = parent.view.popup_row(parent.bounds, 2, |i| rows.item(0, i));
    assert_eq!(stack.top().bounds.x, parent.bounds.right());
    assert_eq!(stack.top().bounds.y, row.y - Menu::POPUP_ROW_INSET);

    stack.hover_page(Some(0));
    assert_eq!(stack.close_over(), Some(0));
    stack.replace(Menu::popup());
    let single = Rows(&["One"]);
    let size = stack.size(&mut text, Scale::ONE, &single);
    assert_eq!(
        size,
        MenuStack::default().size(&mut text, Scale::ONE, &single)
    );
}
