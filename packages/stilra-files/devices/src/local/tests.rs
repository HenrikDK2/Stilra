#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::os::unix::fs::symlink;

use stilra_os_files::{file_tree::Stage, mountinfo};

use super::*;

fn parse(text: &str) -> Vec<LocalShare> {
    sections(text, &Options::default())
        .iter()
        .filter_map(Section::share)
        .collect()
}

#[test]
fn usershares_inherit_visibility_from_the_template_or_global_defaults() {
    for config in [
        "",
        "[global]\nbrowseable = No",
        "[global]\nusershare max shares = 0",
        "[global]\nusershare template share = Hidden",
        "[global]\nusershare template share = Hidden\n[Hidden]\navailable = No",
    ] {
        assert!(configured(config, || panic!("unexpected usershare query")).is_empty());
    }
    let rows = configured(
        "[global]\nbrowseable = No\nusershare template share = Example\n[Example]\nbrowseable = Yes",
        || "[Shared]\npath=/srv/Shared".into(),
    );
    assert_eq!(rows[0].name, "Shared");
}

#[test]
fn effective_exports_respect_defaults_and_reject_templates_and_printers() {
    let rows = parse(
        "[global]
         browseable = No
         [Hidden]
         path = /srv/private
         [Projects]
         browseable = Yes
         path = /srv/project files
         [Offline]
         browseable = Yes
         available = No
         path = /srv/offline",
    );
    assert_eq!(
        rows,
        [LocalShare {
            name: "Projects".into(),
            path: "/srv/project files".into(),
        }]
    );
    assert!(
        parse(
            "[homes]
         path = /home
         [HOMES]
         path = /home
         [Printers]
         path = /srv/p
         [GLOBAL]
         path = /srv/g
         [Private$]
         path = /srv/hide
         [Print]
         printable = Yes
         path = /tmp
         [Home]
         path = /home/%U
         [Relative]
         path = folder"
        )
        .is_empty()
    );
}

#[test]
fn usershares_respect_hidden_paths_and_mount_boundaries() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".shares-").unwrap();
    let root = stage.path();
    for dir in ["photos", "hidden", "remote"] {
        fs::create_dir(root.join(dir)).unwrap();
    }
    symlink(root.join("photos"), root.join("alias")).unwrap();
    symlink(root.join("hidden"), root.join("link")).unwrap();
    fs::write(root.join("file"), b"").unwrap();
    let info = format!(
        "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n22 21 0:55 / {} rw - cifs //nas/photos rw\n",
        root.join("remote").display()
    );
    let mounts: Vec<_> = mountinfo::parse(info.as_bytes()).collect();
    let hidden = [root.join("hidden").display().to_string()];
    let mut shares = Vec::new();
    for name in [
        "photos", "alias", "link", "hidden", "remote", "missing", "file",
    ] {
        shares.extend(parse(&format!(
            "[{name}]\npath={}\ncomment=Some text\nusershare_acl=Everyone:R,\nguest_ok=n\n",
            root.join(name).display()
        )));
    }
    assert_eq!(
        accessible(shares, &mounts, &hidden),
        [LocalShare {
            name: "photos".into(),
            path: root.join("photos"),
        }]
    );
}
