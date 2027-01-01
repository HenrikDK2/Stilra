#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
use super::*;
#[test]
fn overdue_tick_skips_backlog() {
    assert_eq!(next_tick(10, 45, 10), 50);
    assert_eq!(next_tick(10, 10, 10), 20);
}
#[test]
fn reject_changed_responder() {
    assert!(same_responder(17, 18).is_err());
    assert!(same_responder(17, 17).is_ok());
}

#[test]
fn capture_modes_share_host_fields_but_have_unique_ids() {
    let session = Session::with("wayland-7".into(), "/run/user/1000".into()).unwrap();
    let metadata = |mode: &str| {
        let mut row = Dict::new();
        row.insert("mode", mode);
        insert_host(&mut row, &session, 7).unwrap();
        Value::Dict(row)
    };
    let timed = metadata("timed");
    let rolling = metadata("rolling");
    for field in [
        "schema_version",
        "clock_domain",
        "boot_id",
        "wm_pid",
        "wayland_display",
        "os_release",
    ] {
        assert!(timed.has(field));
        assert_eq!(timed[field], rolling[field]);
    }

    assert_ne!(timed["capture_id"], rolling["capture_id"]);
}

#[test]
fn late_gpu_arms_immediately_and_removal_disarms() {
    assert_eq!(gpu_due(None, 10, false), None);
    assert_eq!(gpu_due(None, 20, true), Some(20));
    assert_eq!(gpu_due(Some(30), 22, true), Some(30));
    assert_eq!(gpu_due(Some(30), 24, false), None);
}
