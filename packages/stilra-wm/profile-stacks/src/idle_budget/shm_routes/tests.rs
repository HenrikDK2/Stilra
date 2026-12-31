#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::rc::Rc;

fn route(stage: i64, detail: i64) -> crate::events::Event {
    Rc::new(obj! {"args" => obj! {
        "arg0" => 184, "arg1" => stage, "arg2" => detail, "arg3" => 43870080,
    }})
}

#[test]
fn fallback_counts_do_not_imply_full_copies_or_device_errors() {
    // Surface 184 had a prepared decision for 20 of its 23 applied commits.
    let mut routes = vec![route(0, 261); 20];
    routes.extend(vec![route(1, 11); 20]);
    routes.extend(vec![route(1, 261); 3]);
    let costs = ["SHM", "prepared SHM", "DMA-BUF"].map(|kind| {
        obj! { "surface" => 184, "route" => kind, "copied_bytes" => 43870080 }
    });
    let summary = summarize(&routes, &[], &costs);
    let row = &summary[0];
    assert_eq!(row["applied"].i(), 23);
    assert_eq!(row["recorded_shm_copy_bytes"].i(), 87_740_160);
    assert!(row["reasons"][0]["reason"].s().contains("pool"));
    for text in [sentence(&summary).unwrap(), markdown(&summary).join(" ")] {
        assert!(text.contains("23/23"), "{text}");
        assert!(text.contains("83.68 MiB"), "{text}");
        assert!(!text.contains("kernel or device"), "{text}");
        assert!(!text.contains("errno 0"), "{text}");
        assert!(!text.contains("copied on the CPU"), "{text}");
    }
}

#[test]
fn legacy_refusal_does_not_infer_a_step_or_zero_bytes() {
    let summary = summarize(&[route(1, 5)], &[], &[]);
    assert_eq!(summary[0]["reasons"][0]["reason"].s(), "SHM import refused");
    assert!(summary[0]["recorded_shm_copy_bytes"].is_null());
    assert!(markdown(&summary).join(" ").contains("unavailable"));
}

#[test]
fn no_damage_with_explicit_zero_is_measured() {
    let costs = [obj! {"surface" => 184, "route" => "SHM", "copied_bytes" => 0}];
    let summary = summarize(&[route(1, 9)], &[], &costs);
    assert_eq!(summary[0]["recorded_shm_copy_bytes"].as_i64(), Some(0));
    assert!(markdown(&summary).join(" ").contains("0.00 MiB"));
}
