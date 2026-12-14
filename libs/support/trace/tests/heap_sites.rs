use stilra_sys_profiling::heap_profile::{Site, Snapshot, Subsystem};
use stilra_trace::profile::write_heap_sites;

fn encoded(snapshot: &Snapshot, enabled: bool) -> String {
    let mut bytes = Vec::new();
    write_heap_sites(&mut bytes, snapshot, enabled).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn heap_sites_preserve_the_snapshot_schema_and_order() {
    let snapshot = Snapshot {
        sites: vec![
            Site {
                frames: vec![0x10, 0x20],
                subsystem: Subsystem::Render,
                live_bytes: 64,
                samples: 2,
                recent_bytes: 32,
                oldest_age_s: 9,
            },
            Site {
                frames: Vec::new(),
                subsystem: Subsystem::Config,
                live_bytes: 16,
                samples: 1,
                recent_bytes: 16,
                oldest_age_s: 2,
            },
            Site {
                frames: vec![0xff],
                subsystem: Subsystem::Render,
                live_bytes: 4,
                samples: 1,
                recent_bytes: 0,
                oldest_age_s: 70,
            },
        ],
        mean_bytes: 4096,
        live_samples: 4,
        dropped: 1,
        running_s: 90,
    };

    assert_eq!(
        encoded(&snapshot, true),
        concat!(
            r#"{"enabled":true,"mean_bytes":4096,"live_samples":4,"dropped":1,"#,
            r#""running_s":90,"estimated_live_bytes":84,"by_subsystem":{"config":16,"render":68},"#,
            r#""sites":[{"live_bytes":64,"samples":2,"recent_bytes":32,"oldest_age_s":9,"#,
            r#""subsystem":"render","frames":["0x10","0x20"]},"#,
            r#"{"live_bytes":16,"samples":1,"recent_bytes":16,"oldest_age_s":2,"#,
            r#""subsystem":"config","frames":[]},"#,
            r#"{"live_bytes":4,"samples":1,"recent_bytes":0,"oldest_age_s":70,"#,
            r#""subsystem":"render","frames":["0xff"]}]}"#
        )
    );
}

#[test]
fn omitted_sites_still_contribute_to_heap_totals() {
    let snapshot = Snapshot {
        sites: (0..251)
            .map(|index| Site {
                frames: vec![index],
                subsystem: Subsystem::Icons,
                live_bytes: 2,
                samples: 1,
                recent_bytes: 0,
                oldest_age_s: 1,
            })
            .collect(),
        live_samples: 251,
        ..Snapshot::default()
    };
    let json = encoded(&snapshot, true);

    assert!(json.contains(r#""estimated_live_bytes":502,"by_subsystem":{"icons":502}"#));
    assert_eq!(json.matches(r#""live_bytes":"#).count(), 250);
    assert!(json.ends_with(r#""frames":["0xf9"]}]}"#));
    assert!(!json.contains(r#""frames":["0xfa"]"#));
}

#[test]
fn empty_disabled_heap_remains_explicit() {
    assert_eq!(
        encoded(&Snapshot::default(), false),
        concat!(
            r#"{"enabled":false,"mean_bytes":0,"live_samples":0,"dropped":0,"running_s":0,"#,
            r#""estimated_live_bytes":0,"by_subsystem":{},"sites":[]}"#
        )
    );
}

#[test]
fn heap_serialization_propagates_write_failures() {
    let mut storage = [0; 16];
    let error =
        write_heap_sites(&mut storage.as_mut_slice(), &Snapshot::default(), true).unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::WriteZero);
}
