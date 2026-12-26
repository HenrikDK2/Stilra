use super::*;
fn custom_background(count: usize) -> crate::app::menu::MenuData {
    let mut menu = folder(false, None);
    menu.kind = MenuKind::Empty { show_sort: false };
    menu.actions = (0..count)
        .map(|i| crate::app::menu::Custom::new(&format!("action-{i}")))
        .collect();
    menu.layout = Some((0..count).map(Choice::Custom).collect());
    menu
}
#[test]
fn background_custom_uses_displayed_folder() {
    use crate::app::menu::Command;
    use stilra_app::ui::widgets::MenuAction;
    let menu = custom_background(1);
    let Some(Command::Custom(action, Some(path), directory)) =
        menu.command(MenuAction::Activate(0), false)
    else {
        panic!("missing custom action")
    };

    assert_eq!(action.argv(&path, directory).1, path);
}
#[test]
fn seventeenth_command_is_accessible() {
    let menu = custom_background(17);
    let rows = menu.declaration(false).rows();
    assert_eq!(rows.len(), 17);
    assert_eq!(rows.at(16).1.label, "action-16");
}
