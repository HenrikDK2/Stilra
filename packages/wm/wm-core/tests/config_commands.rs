//! Configured launches preserve the shared command parser and diagnostic spans.

use wm_core::{
    action::Action,
    config::{Combo, Config, command_words},
    keymap::Mods,
};

const MODIFIER: Mods = Mods::SUPER;

#[test]
fn public_command_parser_matches_configured_commands() {
    const COMMAND: &str = r#""/opt/Work apps/editor" --title "café #2" "" path\name"#;
    let expected = command_words(COMMAND).unwrap();
    assert_eq!(
        expected,
        [
            "/opt/Work apps/editor",
            "--title",
            "café #2",
            "",
            r"path\name"
        ]
    );
    let source = format!(
        r#"terminal = {COMMAND} # terminal
app command-fixture {{
    start = {COMMAND} # autostart
}}
keybinds {{
    Mod+Tab = spawn {COMMAND} # shortcut
}}
"#
    );
    let config = Config::parse(&source, MODIFIER).unwrap();
    assert_eq!(config.terminal.as_deref(), Some(COMMAND));
    let app = config
        .apps
        .iter()
        .find(|app| app.pattern == "command-fixture")
        .expect("configured app rule");
    assert_eq!(app.start.as_deref(), Some(expected.as_slice()));
    let binding = Combo {
        modifiers: MODIFIER,
        key: stilra_input::keys::KEY_TAB,
    };
    let Some(Action::Spawn(index)) = config.keys.action(MODIFIER, binding) else {
        panic!("expected configured spawn binding");
    };
    assert_eq!(config.keys.commands[index], COMMAND);
}

#[test]
fn invalid_commands_keep_messages_and_source_positions() {
    const SOURCE: &str = concat!(
        "terminal = \"\"\n",
        "launcher = \"unfinished\n",
        "bell = \"\"\n",
        "app command-fixture {\n",
        "    start = \"unfinished\n",
        "}\n",
        "keybinds {\n",
        "    Mod+Tab = spawn \"\"\n",
        "}\n",
    );
    let errors = Config::parse(SOURCE, MODIFIER)
        .err()
        .expect("invalid commands should fail");
    let expected = [
        (1, 12, 2, "Enter a command name."),
        (2, 12, 11, "Close the double quote."),
        (3, 8, 2, "Enter a command name."),
        (5, 13, 11, "Close the double quote."),
        (8, 15, 8, "Enter a command name."),
    ];
    assert_eq!(errors.len(), expected.len());

    for (error, (line, column, width, message)) in errors.iter().zip(expected) {
        assert_eq!(
            (error.line, error.column, error.width),
            (line, column, width)
        );
        assert_eq!(error.message, message);
        assert_eq!(error.expected, "a command with optional arguments");
        assert_eq!(error.source, SOURCE.lines().nth(line - 1).unwrap());
    }
}
