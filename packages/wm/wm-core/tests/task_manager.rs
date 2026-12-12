//! Task Manager is a fixed shortcut, independent of the configured main modifier.

use wm_core::{
    action::Action,
    config::{Combo, Config, DEFAULT_CONFIG},
    keymap::{self, Mods},
};

fn delete(modifiers: Mods) -> Combo {
    Combo {
        modifiers,
        key: 111,
    }
}

#[test]
fn ctrl_alt_delete_launches_task_manager() {
    let chord = Mods::CTRL | Mods::ALT;
    for modifier in [Mods::SUPER, Mods::ALT] {
        let keys = Config::parse("", modifier).unwrap().keys;
        let Some(Action::Spawn(index)) = keys.action(modifier, delete(chord)) else {
            panic!("expected a spawn binding for Ctrl+Alt+Delete");
        };
        assert_eq!(
            keymap::lookup(modifier, chord, 111),
            Some(Action::Spawn(index))
        );
        assert_eq!(keys.commands[index], "stilra-task-manager");
        for other in [Mods::NONE, Mods::CTRL, Mods::ALT, chord | Mods::SHIFT] {
            assert_eq!(keys.action(modifier, delete(other)), None);
        }
    }
    assert!(DEFAULT_CONFIG.lines().any(|line| {
        line.split_once('=').is_some_and(|(key, value)| {
            key.trim() == "Ctrl+Alt+Delete" && value.trim() == "spawn stilra-task-manager"
        })
    }));
}

#[test]
fn ctrl_alt_delete_can_be_rebound_or_disabled() {
    for (value, expected) in [("terminal", Some(Action::Terminal)), ("none", None)] {
        let source = format!("keybinds {{\n Ctrl+Alt+Delete = {value}\n}}\n");
        let keys = Config::parse(&source, Mods::SUPER).unwrap().keys;
        assert_eq!(
            keys.action(Mods::SUPER, delete(Mods::CTRL | Mods::ALT)),
            expected
        );
    }
}

#[test]
fn task_manager_validates_initial_view() {
    let parse =
        |entry: &str| Config::parse(&format!("task-manager {{\n    {entry}\n}}\n"), Mods::SUPER);
    for view in ["all", "applications", "background", "system"] {
        parse(&format!("initial-view = {view}")).unwrap();
    }
    assert!(parse("initial-view = unknown").is_err());
    assert!(parse("typo = all").is_err());
}
