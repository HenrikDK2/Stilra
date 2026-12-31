#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::os::unix::fs::symlink;

use stilra_os_files::file_tree::Stage;

use super::super::tests::folder;
use super::*;

#[test]
fn sambas_own_configuration_is_understood_in_any_spelling() {
    let text = "[global]\n  Usershare Max Shares = 100\nusershare path=/srv/user\npath = /ignored\n\
        # path = /comment\n[Media]\n directory = \"/srv/media\"\n[homes]\npath = /home/%U\n\
        [stilra-managed-exports]\ndirectory = /var/empty\n";
    let found = parse(text);
    assert_eq!(
        found.folders,
        [folder("Media", "/srv/media", Keeper::System, &[])]
    );
    assert_eq!(found.usershares.as_deref(), Some(Path::new("/srv/user")));
    assert_eq!(parse("[global]\n").usershares, None, "off by default");
    let off = text.replace("100", "0");
    assert_eq!(parse(&off).usershares, None);
}

#[test]
fn a_usershare_belongs_to_whoever_made_it() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".share-list-").unwrap();
    let file = stage.path().join("photos");
    fs::write(
        &file,
        "#VERSION 2\npath=/home/alex/Photos\ncomment=\nusershare_acl=S-1-1-0:R\nguest_ok=n\nsharename=Photos\n",
    )
    .unwrap();
    let mine = folder("Photos", "/home/alex/Photos", Keeper::Usershare, &[]);
    assert_eq!(usershare(&file), Some(mine));
    symlink(&file, stage.path().join("link")).unwrap();
    assert_eq!(usershare(&stage.path().join("link")), None);
    fs::write(&file, "damaged").unwrap();
    assert_eq!(usershare(&file), None);
}
