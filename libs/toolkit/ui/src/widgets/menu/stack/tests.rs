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

#[test]
fn reused_stack_remeasures_rows_and_fractional_scale() {
    let mut text = Text::new("Inter", "monospace");
    let mut stack = MenuStack::default();
    let mut previous = None;
    for (rows, scale) in [
        (Rows(&["One"]), Scale::ONE),
        (Rows(&["A reasonably long menu label"]), Scale::ONE),
        (
            Rows(&["A reasonably long menu label"]),
            Scale::from_units(138),
        ),
        (Rows(&["One", "Two"]), Scale::from_units(138)),
    ] {
        let size = stack.size(&mut text, scale, &rows);
        assert_eq!(size, MenuStack::default().size(&mut text, scale, &rows));
        let key = stack.measured.unwrap().0;
        assert_ne!(previous, Some(key));
        previous = Some(key);
        assert_eq!(stack.size(&mut text, scale, &rows), size);
    }
    stack.invalidate_layout();
    assert!(stack.measured.is_none());
}

#[test]
fn changed_parent_rows_reposition_children_and_allow_missing_anchor() {
    struct Parent(bool);
    impl MenuRows for Parent {
        fn count(&self, _: usize) -> usize {
            2
        }
        fn item(&self, page: usize, row: usize) -> PopupItem<'_> {
            let mut item = PopupItem::new("Command");
            if self.0 && page == 0 && row == 1 {
                item.section = true;
                item = item.shortcut("Ctrl+Alt+Shift+F12");
            }
            item
        }
    }
    let mut text = Text::new("Inter", "monospace");
    let mut stack = MenuStack::default();
    stack.open(1, Menu::popup());
    stack.size(&mut text, Scale::ONE, &Parent(false));
    let before = stack.top().bounds;
    stack.size(&mut text, Scale::ONE, &Parent(true));
    assert!(stack.top().bounds.y > before.y);
    assert!(stack.top().bounds.x > before.x);
    stack.size(&mut text, Scale::ONE, &Rows(&[]));
    assert_eq!(stack.top().bounds.y, 0);
}

#[test]
fn replacement_retargets_without_inheriting_press() {
    struct Choice(bool);
    impl MenuRows for Choice {
        fn count(&self, _: usize) -> usize {
            1
        }
        fn item(&self, _: usize, _: usize) -> PopupItem<'_> {
            PopupItem::new("One").enabled(self.0)
        }
    }

    let mut text = Text::new("Inter", "monospace");
    let mut stack = MenuStack::default();
    let rows = Choice(true);
    stack.size_at(&mut text, Scale::ONE, &rows, 1);
    let at = Some((Menu::POPUP_ROW_INSET + 1, Menu::POPUP_ROW_INSET + 1));
    stack.hover(at, &rows, 2);
    assert_eq!(stack.hit(), Some(0));
    stack.button(true, 3);
    stack.size_at(&mut text, Scale::ONE, &rows, 4);
    assert_eq!(stack.button(false, 5).1, Some(0));

    stack.button(true, 6);
    stack.replace(Menu::popup());
    stack.size_at(&mut text, Scale::ONE, &rows, 7);
    assert_eq!(stack.hit(), Some(0));
    assert_eq!(stack.button(false, 8).1, None);

    stack.button(true, 9);
    stack.size_at(&mut text, Scale::ONE, &Choice(false), 10);
    assert_eq!(stack.hit(), None);
    stack.size_at(&mut text, Scale::ONE, &rows, 11);
    assert_eq!(stack.hit(), Some(0));
    assert_eq!(stack.button(false, 12).1, None);
    stack.keyboard();
    stack.replace(Menu::popup());
    stack.size_at(&mut text, Scale::ONE, &rows, 13);
    assert_eq!(stack.hit(), None);
}
