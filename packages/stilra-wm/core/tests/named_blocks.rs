//! `output NAME { }` blocks: a monitor is named by connector, or by make, model and serial.

use wm_core::{config::Config, keymap::Mods};

fn names(source: &str) -> Vec<String> {
    Config::parse(source, Mods::SUPER)
        .unwrap()
        .named_outputs
        .into_iter()
        .map(|output| output.name)
        .collect()
}

#[test]
fn a_name_with_spaces_stands_in_quotes() {
    let source = "output \"ACM Wide 27 #42\" { # desk\n scale = 2\n}\noutput \"DP-1\" {\n vrr = on\n}\noutput DP-2 {\n vrr = on\n}\n";
    assert_eq!(names(source), ["ACM Wide 27 #42", "DP-1", "DP-2"]);
}

#[test]
fn a_malformed_name_is_reported_at_its_line() {
    for header in [
        "output ACM Wide",
        "output \"ACM Wide",
        "output \"",
        "output \"\"",
        "output \"a\" b",
    ] {
        let errors = Config::parse(&format!("{header} {{\n scale = 2\n}}\n"), Mods::SUPER)
            .err()
            .unwrap_or_default();
        assert_eq!(errors.len(), 1, "{header}: {errors:?}");
        assert_eq!(errors[0].line, 1);
        assert!(errors[0].expected.contains("output NAME"), "{errors:?}");
    }
}

#[test]
fn one_monitor_has_one_block_with_or_without_quotes() {
    let source = "output DP-1 {\n vrr = on\n}\noutput \"DP-1\" {\n scale = 2\n}\n";
    let errors = Config::parse(source, Mods::SUPER).err().unwrap();
    assert_eq!((errors.len(), errors[0].line), (1, 4), "{errors:?}");
}
