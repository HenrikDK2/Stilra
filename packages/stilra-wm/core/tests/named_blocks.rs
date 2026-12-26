//! `output NAME { }` blocks: a monitor is named by connector, or by make, model and serial.
//! It can be the primary one, own workspaces and have its own wallpaper.

use wm_core::{
    config::{Config, WorkspaceMode, monitor_settings},
    keymap::Mods,
};

fn parse(source: &str) -> Config {
    Config::parse(source, Mods::SUPER).unwrap_or_else(|errors| panic!("{errors:?}"))
}

fn owned(config: &Config, name: &str) -> Vec<usize> {
    let output = config.named_output(name).unwrap();
    output.workspaces.iter().collect()
}

fn names(source: &str) -> Vec<String> {
    parse(source)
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

#[test]
fn workspaces_are_free_until_a_block_says_otherwise() {
    let config = parse("output DP-1 {\n scale = 2\n}\n");
    assert_eq!(config.workspaces, WorkspaceMode::Free);
    assert!(config.named_outputs[0].workspaces.is_empty());
    assert!(!config.named_outputs[0].primary);
    assert!(config.warnings.is_empty());

    let config = parse(
        "output {\n workspaces = numbered\n}\noutput DP-1 {\n primary = yes\n workspaces = 7 1 10\n}\n",
    );
    assert_eq!(config.workspaces, WorkspaceMode::Numbered);
    assert_eq!(owned(&config, "DP-1"), [0, 6, 9]);
    assert!(config.named_outputs[0].primary);
}

#[test]
fn the_first_claim_of_a_workspace_and_of_primary_wins_with_a_warning() {
    let config = parse(
        "output DP-1 {\n workspaces = 1 4\n primary = yes\n}\noutput DP-2 {\n workspaces = 2 4\n primary = yes\n}\noutput DP-3 {\n primary = no\n}\n",
    );
    assert_eq!(owned(&config, "DP-1"), [0, 3]);
    assert_eq!(owned(&config, "DP-2"), [1]);
    let primary: Vec<_> = config.named_outputs.iter().map(|o| o.primary).collect();
    assert_eq!(primary, [true, false, false]);
    let warnings: Vec<_> = config
        .warnings
        .iter()
        .map(|warning| (warning.line, warning.column, warning.message.as_str()))
        .collect();
    assert_eq!(
        warnings,
        [
            (6, 17, "Workspace 4 already belongs to DP-1."),
            (7, 12, "DP-1 is already the primary monitor."),
        ]
    );
}

#[test]
fn wrong_workspace_settings_are_reported_where_they_stand() {
    for (block, value, column) in [
        ("output", "1 2", 15),
        ("output", "fre", 15),
        ("output DP-1", "numbered", 15),
        ("output DP-1", "1 11", 17),
        ("output DP-1", "0", 15),
        ("output DP-1", "3 3", 17),
        ("output DP-1", "1,2", 15),
    ] {
        let source = format!("{block} {{\n workspaces = {value}\n}}\n");
        let errors = Config::parse(&source, Mods::SUPER).err().unwrap();
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert_eq!((errors[0].line, errors[0].column), (2, column), "{source}");
    }
}

#[test]
fn a_block_that_names_the_monitor_wins_over_one_that_names_its_connector() {
    let config = parse(
        "output DP-1 {\n scale = 2\n position = 10,0\n workspaces = 1\n}\noutput \"ACM Wide 42\" {\n scale = 1\n transform = 90\n workspaces = 2\n}\n",
    );
    let settings =
        |connector, description| monitor_settings(&config.named_outputs, connector, description);
    let both = settings("DP-1", "ACM Wide 42").unwrap();
    assert_eq!(both.scale_120, Some(120));
    assert_eq!(both.position, Some((10, 0)));
    assert_eq!(both.transform, stilra_scale::Transform::parse("90"));
    assert_eq!(both.workspaces.iter().collect::<Vec<_>>(), [1]);

    let moved = settings("DP-7", "ACM Wide 42").unwrap();
    assert_eq!((moved.scale_120, moved.position), (Some(120), None));
    let other = settings("DP-1", "ACM Wide 43").unwrap();
    assert_eq!((other.scale_120, other.transform), (Some(240), None));
    assert_eq!(settings("DP-2", ""), None);
}

#[test]
fn a_wallpaper_block_for_one_monitor_overrides_the_shared_one_in_any_order() {
    let config = parse(
        "wallpaper \"ACM Wide 42\" {\n color = #102030 # night\n}\nwallpaper {\n mode = fit\n}\nwallpaper DP-1 {\n path = @default\n mode = tile\n}\n",
    );
    let expected = [
        "--mode",
        "fit",
        "--output",
        "ACM Wide 42",
        "--color",
        "#102030",
        "--output",
        "DP-1",
        "--mode",
        "tile",
        "--reset",
        "path",
    ];
    assert_eq!(config.wallpaper.unwrap(), expected);
    assert_eq!(parse("").wallpaper, None);

    let errors = Config::parse("wallpaper DP-1 {\n mode = big\n}\n", Mods::SUPER);
    assert_eq!(errors.err().unwrap()[0].line, 2);
}

#[test]
fn wallpaper_resets_survive_validation_for_every_target() {
    // The compositor compares this argument list to decide whether to restart
    // the companion on reload, so a reset must differ from an omitted key.
    let keys = [
        "color",
        "duration",
        "interval",
        "mode",
        "order",
        "path",
        "transition",
    ];
    for target in ["", " DP-1", " \"ACM Wide 42\""] {
        let mut source = format!("wallpaper{target} {{\n");
        let mut expected = Vec::new();
        if !target.is_empty() {
            expected.extend(["--output", target.trim().trim_matches('"')]);
        }

        for key in keys {
            source.push_str(key);
            source.push_str(" = @default\n");
            expected.extend(["--reset", key]);
        }

        source.push_str("}\n");
        assert_eq!(parse(&source).wallpaper.unwrap(), expected);
    }

    for setting in [
        "unknown = @default",
        "mode = @defaults",
        "interval = 0s",
        "color = red",
    ] {
        let source = format!("wallpaper DP-1 {{\n {setting}\n}}\n");
        let errors = Config::parse(&source, Mods::SUPER).err().unwrap();
        assert_eq!(errors.len(), 1, "{setting}: {errors:?}");
        assert_eq!(errors[0].line, 2);
    }
}
