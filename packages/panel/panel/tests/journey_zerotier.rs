//! Exercise the real panel with an isolated service and no controller directory.
use std::{fs, os::unix::fs::PermissionsExt};
use stilra_journey::{
    BUTTON_LEFT, Clock, Journey, Meta, Options, Pixels,
    panel::{click, panel_control, write},
};

const ZEROTIER: Meta = Meta {
    name: "panel_zerotier",
    risk: "ZeroTier is hidden on an active service, copies the wrong network ID or joins an invalid network",
    doc: "docs/usage/panel.md#zerotier",
    paths: &["packages/panel/panel", "packages/panel/panel-system"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

#[test]
fn panel_zerotier() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };
    stilra_journey::run(&ZEROTIER, options, |j: &mut Journey| {
        let bin = j.home().join("bin");
        let system = write(
            &bin,
            "systemctl",
            "#!/bin/sh\necho 'LoadState=loaded\nUnitFileState=enabled\nActiveState=active\nWantedBy=multi-user.target'\n",
        );
        let cli = write(
            &bin,
            "zerotier-cli",
            r#"#!/bin/sh
case "$*" in
  "-j info") echo '{"address":"8056c2e21c","online":true}' ;;
  "-j listnetworks")
    echo '[{"nwid":"8056c2e21c000001","name":"Studio","status":"OK","assignedAddresses":["10.42.0.12/24"]}]'
    : > "$HOME/listed" ;;
  join*) echo "$*" >> "$HOME/joins" ;;
  *) exit 1 ;;
esac
"#,
        );
        for path in [system, cli] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        j.launch_env(
            env!("CARGO_BIN_EXE_panel"),
            &[],
            &[("WM_TEST_PANEL_ZEROTIER", bin.to_str().unwrap())],
        );
        j.until("active service", |j| {
            j.layer("panel").is_some() && j.home().join("listed").is_file()
        });
        j.until_frame("shield", |f| {
            f.pixels([26, 678, 20, 20])
                .filter(|(_, _, [r, _, _])| *r > 150)
                .count()
                > 12
        });

        click(j, (36, 688), BUTTON_LEFT);
        let list = j.until_frame("active service switch above the network", |f| {
            f.rgb(420, 688)[0] > 160
        });
        // Studio occupies the same first-row baseline as the VPN card.
        assert!(
            list.pixels([140, 734, 48, 6])
                .any(|(_, _, [r, _, _])| r > 150)
        );
        j.shot("list");
        click(j, (190, 734), BUTTON_LEFT);
        j.until_frame("network details", |f| {
            // The compositor can move the previous list buffer before the IP appears.
            f.pixels([362, 582, 88, 18])
                .filter(|(_, _, [r, _, _])| *r > 150)
                .count()
                > 40
        });
        j.shot("network");
        copy_network_id(j);
        j.key("Escape");
        j.until_frame("network list", |f| f.rgb(420, 688)[0] > 160);
        click(j, (190, 770), BUTTON_LEFT);
        j.until_frame("join form", |f| {
            f.rgb(420, 688)[0] < 160 && f.rgb(94, 700)[0] > 160
        });
        j.text("0123");
        j.key("Return");
        j.until_frame("incomplete ID", |f| {
            f.pixels([123, 693, 12, 12])
                .any(|(_, _, [r, _, _])| r > 150)
        });
        j.shot("invalid");
        assert!(!j.home().join("joins").exists());
        j.key("Ctrl+a");
        j.key("Ctrl+v");
        j.until_frame("pasted ID", |f| f.rgb(380, 770)[0] > 200);
        j.shot("valid");
        j.key("Return");
        j.until("submitted ID", |j| {
            fs::read_to_string(j.home().join("joins")).is_ok_and(|s| !s.is_empty())
        });
        assert_eq!(
            fs::read_to_string(j.home().join("joins")).unwrap(),
            "join 8056c2e21c000001\n"
        );
    });
}

fn copy_network_id(j: &mut Journey) {
    // Back, status, virtual IP, disclosure.
    for _ in 0..4 {
        j.key("Tab");
    }
    j.key("Return");
    j.until_frame("expanded network and device IDs", |f| {
        // The header stays anchored. Wait for both right-aligned IDs.
        [[308, 653, 146, 16], [364, 690, 90, 16]]
            .into_iter()
            .all(|rect| f.pixels(rect).filter(|(_, _, [r, _, _])| *r > 150).count() > 40)
    });
    j.shot("expanded");
    j.key("Tab");
    j.key("Ctrl+c");
    j.until_frame("copy status", |f| {
        f.pixels([378, 504, 78, 26])
            .any(|(_, _, [r, _, _])| r > 150)
    });
    j.shot("copied");
}

stilra_journey::catalog!(ZEROTIER);
