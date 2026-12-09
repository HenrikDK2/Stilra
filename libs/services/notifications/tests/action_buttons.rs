use stilra_notifications::Action;

fn action(key: &str, label: &str) -> Action {
    Action {
        key: key.into(),
        label: label.into(),
    }
}

#[test]
fn default_and_generic_labels_are_never_buttons() {
    for hidden in [
        action("default", "Open"),
        action("default", "Activate"),
        action("open", ""),
        action("open", "  "),
        action("open", "open"),
        action("open", "Default"),
        action("open", "activate"),
    ] {
        assert!(!hidden.is_button(), "{}/{}", hidden.key, hidden.label);
    }
}

#[test]
fn labelled_actions_are_buttons() {
    assert!(action("open", "Open").is_button());
    assert!(action("snooze", "Snooze").is_button());
}
