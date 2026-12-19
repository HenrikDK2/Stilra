use std::path::Path;

use super::*;

#[test]
fn subdirectory_mount_and_lookup_keep_the_requested_remote_path() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/shared/Allowed/Deep%20Folder");
    let Value::Struct(spec) = &fixture.call.body[0] else {
        panic!("mount spec")
    };
    assert_eq!(
        protocol::bytes(&spec[0]),
        Some(b"/Allowed/Deep Folder".to_vec())
    );
    fixture
        .daemon
        .bus
        .send(fixture.call.reply(Vec::new()))
        .unwrap();
    let reply = fixture.client.reply(fixture.call.serial);
    fixture.dispatch(&reply);
    let due = fixture.service.next_deadline().unwrap();
    fixture
        .service
        .expire(&mut fixture.client.bus, due)
        .unwrap();
    let lookup = fixture
        .daemon
        .receive(|message| message.member.as_deref() == Some("LookupMount"));
    let [Value::Struct(spec)] = lookup.body.as_slice() else {
        panic!("lookup spec")
    };
    assert_eq!(
        protocol::bytes(&spec[0]),
        Some(b"/Allowed/Deep Folder".to_vec())
    );
    let location = fixture.service.active.as_ref().unwrap().location.clone();
    let mount_path = test_gvfs_root().join("shared");
    fixture
        .daemon
        .bus
        .send(lookup.reply(vec![record(&location, mount_path.to_str().unwrap())]))
        .unwrap();
    let reply = fixture.client.reply(lookup.serial);
    let expected = mount_path.join("Allowed/Deep Folder");
    assert!(matches!(
        fixture.dispatch(&reply),
        Some(Event::Ready { path: Some(path), .. }) if path == expected
    ));
}

#[test]
fn legacy_fuse_root_is_accepted_without_filesystem_access() {
    let location = Location::parse("smb://nas/shared/docs").unwrap();
    let runtime = Some(Path::new("/run/user/1000"));
    let home = Some(Path::new("/home/example"));
    let root = "/home/example/.gvfs/smb-share:server=nas,share=shared";
    assert_eq!(
        protocol::mounted_in(&[record(&location, root)], &location, runtime, home).unwrap(),
        Some(PathBuf::from(root).join("docs"))
    );
    for invalid in [
        "/home/example/.gvfs-other/shared",
        "/home/example/.gvfs/./shared",
        "/home/example/.gvfs/../shared",
        "/home/example/.gvfs/shared/nested",
        "/tmp/gvfs/shared",
        "/home/other/.gvfs/shared",
    ] {
        assert!(
            protocol::mounted_in(&[record(&location, invalid)], &location, runtime, home).is_err()
        );
    }
}

#[test]
fn missing_fuse_export_has_one_distinct_actionable_failure() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/shared");
    let location = fixture.service.active.as_ref().unwrap().location.clone();
    assert!(fixture.mounted(record(&location, "")).is_none());
    let deadline = fixture.service.active.as_ref().unwrap().deadline;
    let event = fixture
        .service
        .expire(&mut fixture.client.bus, deadline)
        .unwrap();
    let Some(Event::Failed { error, .. }) = event else {
        panic!("expected FUSE failure");
    };
    assert_eq!(error.kind(), io::ErrorKind::NotConnected);
    assert_eq!(errors::reason(&error), "fuse_unavailable");
    assert!(error.to_string().contains("GVfs FUSE service"));
    assert!(
        fixture
            .service
            .expire(&mut fixture.client.bus, deadline + 1)
            .unwrap()
            .is_none()
    );
}
