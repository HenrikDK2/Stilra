use super::*;
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
};
use stilra_sys::peercred::effective_uid;
use stilra_test::Sandbox;

const RED: u32 = 0xffff_0000;
const GREEN: u32 = 0xff00_ff00;
const BLUE: u32 = 0xff00_00ff;
const WHITE: u32 = 0xffff_ffff;

/// An account with a red picture for every monitor, a green one for DP-2 and a blue one for the
/// monitor `ACM Wide 42`.
fn account(label: &str) -> Sandbox {
    let sandbox = Sandbox::new(label);
    let home = sandbox.path();
    for (name, rgb) in [
        ("red", "255 0 0"),
        ("green", "0 255 0"),
        ("blue", "0 0 255"),
    ] {
        fs::write(home.join(name), format!("P3 1 1 255 {rgb}")).unwrap();
    }
    let config = home.join(".config/stilra");
    fs::create_dir_all(&config).unwrap();
    fs::write(
        config.join("config"),
        "wallpaper {\n path = ~/red\n}\nwallpaper DP-2 {\n path = ~/green\n}\n\
         wallpaper \"ACM Wide 42\" {\n path = ~/blue\n}\n",
    )
    .unwrap();
    sandbox
}

/// Stores a white frame as the backdrop service does.
fn publish(store: &Path, name: &str) {
    let account = store.join(effective_uid().to_string());
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&account)
        .unwrap();
    let image = Image {
        width: 1,
        height: 1,
        pixels: vec![WHITE],
    };
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(account.join(name))
        .unwrap()
        .write_all(&published::encode(&image).unwrap())
        .unwrap();
}

fn monitor((connector, description): (&str, &str)) -> Monitor {
    Monitor {
        connector: connector.into(),
        description: description.into(),
    }
}

/// The colour each of `monitors` shows.
fn colors(store: Option<&Path>, home: &Path, monitors: &[(&str, &str)]) -> Vec<u32> {
    let known: Vec<_> = monitors.iter().copied().map(monitor).collect();
    let mut wallpaper = Wallpaper::find(store, Some(home), effective_uid(), &known).unwrap();
    assert!(
        wallpaper.configured.len() <= 3,
        "one picture for each setting"
    );

    monitors
        .iter()
        .map(|(connector, description)| {
            let names = published::lookup_names(connector, description);
            wallpaper.backdrop(&names, (4, 4)).unwrap().pixels[0]
        })
        .collect()
}

#[test]
fn each_monitor_gets_the_picture_configured_for_it() {
    let sandbox = account("wallpaper-own");
    let monitors = [
        ("DP-1", ""),
        ("DP-2", ""),
        ("DP-3", "ACM Wide 42"),
        ("DP-4", ""),
    ];
    let shown = colors(None, sandbox.path(), &monitors);
    assert_eq!(shown, [RED, GREEN, BLUE, RED]);
}

#[test]
fn what_the_desktop_showed_wins_and_other_monitors_keep_their_own() {
    let sandbox = account("wallpaper-shown");
    let store = sandbox.path().join("store");
    publish(&store, "DP-2");
    // Only DP-2 was in use. DP-4 has nothing of its own: it gets the picture for every monitor,
    // as on the desktop, not the one of DP-2.
    let monitors = [("DP-2", ""), ("DP-3", "ACM Wide 42"), ("DP-4", "")];
    let shown = colors(Some(&store), sandbox.path(), &monitors);
    assert_eq!(shown, [WHITE, BLUE, RED]);

    // The login screen cannot read the setting: a frame of the account is the last resort.
    fs::remove_dir_all(sandbox.path().join(".config")).unwrap();
    let shown = colors(Some(&store), sandbox.path(), &monitors);
    assert_eq!(shown, [WHITE; 3]);
}

#[test]
fn a_monitor_never_shows_the_picture_that_is_for_another_one() {
    let sandbox = account("wallpaper-unreadable");
    fs::remove_file(sandbox.path().join("red")).unwrap();
    let known = [monitor(("DP-1", "")), monitor(("DP-2", ""))];
    let mut wallpaper =
        Wallpaper::find(None, Some(sandbox.path()), effective_uid(), &known).unwrap();
    let mut shows = |connector: &str| {
        let names = published::lookup_names(connector, "");
        let image = wallpaper.backdrop(&names, (4, 4))?;
        Some(image.pixels[0])
    };
    assert_eq!(shows("DP-2"), Some(GREEN));
    assert_eq!(shows("DP-1"), None, "the plain gradient");
}

#[test]
fn wallpaper_resets_use_the_accounts_own_fallback_for_each_unpublished_monitor() {
    let sandbox = account("wallpaper-reset");
    let home = sandbox.path();
    fs::write(
        home.join(".config/stilra/config"),
        r#"wallpaper {
    path = ~/red
    mode = solid
    color = #0000ff
}
wallpaper DP-2 {
    mode = @default
}
wallpaper "ACM Wide 42" {
    path = @default
    color = @default
}
"#,
    )
    .unwrap();
    let monitors = [("DP-1", ""), ("DP-2", ""), ("DP-3", "ACM Wide 42")];
    let default = 0xff00_0000 | published::DEFAULT_COLOR;
    assert_eq!(colors(None, home, &monitors), [BLUE, RED, default]);
    let store = home.join("store");
    publish(&store, "DP-2");
    assert_eq!(
        colors(Some(&store), home, &monitors),
        [BLUE, WHITE, default]
    );
}
