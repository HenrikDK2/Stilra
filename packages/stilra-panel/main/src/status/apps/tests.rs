use super::*;
use stilra_desktop::Applications;
use stilra_test::Sandbox;

fn dock(dir: &Sandbox) -> AppGroups {
    let entries = [
        (
            "org.mozilla.firefox",
            "Name=Firefox\nExec=flatpak run org.mozilla.firefox\nCategories=Network;WebBrowser;",
        ),
        (
            "com.discordapp.Discord",
            "Name=Discord\nExec=/opt/discord/Discord\nStartupWMClass=discord\n\
             Categories=Network;InstantMessaging;",
        ),
        (
            "foot",
            "Name=Foot\nExec=foot\nCategories=System;TerminalEmulator;",
        ),
        (
            "files",
            "Name=Files\nExec=files\nCategories=System;FileManager;",
        ),
    ];
    for (id, text) in entries {
        let entry = format!("[Desktop Entry]\nType=Application\n{text}\n");
        std::fs::write(dir.join(format!("{id}.desktop")), entry).unwrap();
    }

    AppGroups::with_applications(Applications::scan(&[dir.path().to_path_buf()]))
}

#[test]
fn an_app_answers_to_every_name_its_streams_may_use() {
    let dir = Sandbox::new("sound-apps");
    let mut dock = dock(&dir);
    let mut list = List(vec![]);
    for id in [
        "org.mozilla.firefox",
        "discord",
        "foot",
        "files",
        "steam_app_620",
    ] {
        list.app(&mut dock, id);
    }
    // A second window class of the same app adds a name, not a row.
    list.app(&mut dock, "Discord");

    let found: Vec<_> = list
        .0
        .iter()
        .map(|app| (app.key.as_str(), app.label.as_str(), app.plays, app.hosts))
        .collect();
    assert_eq!(
        found,
        [
            ("org.mozilla.firefox", "Firefox", true, false),
            ("com.discordapp.Discord", "Discord", true, false),
            ("foot", "Foot", false, true),
            ("files", "Files", false, false),
            ("steam_app_620", "steam_app_620", false, false),
        ]
    );
    let names = |index: usize| &list.0[index].names;
    assert!(
        names(0).iter().all(|name| name != "flatpak"),
        "{:?}",
        names(0)
    );
    assert!(names(1).contains(&"discord".into()) && names(1).contains(&"Discord".into()));
}

#[test]
fn desktop_change_is_consumed_before_second_sync() {
    use crate::tests::wayland::{OUTPUT, Panel};
    let mut panel = Panel::new();
    let mut content = crate::Content::isolated();
    let state = &mut panel.state;
    let screen = state.screens.get_mut(OUTPUT).unwrap();
    screen.options.control = Some(crate::dashboard::popup::Control::Volume);
    screen.audio_tab(true);
    state.sync_sound_apps(&mut content);
    assert!(content.services.media.apps().open());

    let extra = vec![panel_media::Running {
        key: "player".into(),
        label: "Player".into(),
        plays: true,
        ..Default::default()
    }];
    content.services.media.set_running(extra.clone());
    assert_eq!(content.services.media.apps().rows().len(), 1);
    state.desktop.changed = true;
    state.sync_desktop_sound_apps(&mut content);
    assert!(content.services.media.apps().rows().is_empty());
    content.services.media.set_running(extra);
    state.sync_sound_apps(&mut content);
    assert_eq!(content.services.media.apps().rows().len(), 1);
}
