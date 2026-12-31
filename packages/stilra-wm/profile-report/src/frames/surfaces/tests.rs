#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{BTreeMap, Commits, Device, Sample, Surfaces};

fn response(intermediate: u64, source: u64, elapsed: u64) -> Commits {
    let dispatch = 900_000;
    let delivery = 1_000_000;
    let receipt = delivery + elapsed;
    let samples = [
        ("key-dispatch", dispatch, [0, 9, 1, source]),
        ("key-delivery-surface", delivery, [1, 9, 0, dispatch]),
        ("client-commit", 3_000_000, [intermediate, 0, 0, 0]),
        ("client-commit", receipt, [1, 0, 0, 0]),
        ("surface-applied", receipt + 1, [1, 2, receipt, 0]),
        ("frame-surface", receipt + 2, [7, 0, 1, 2]),
    ]
    .map(|(name, timestamp_ns, args)| Sample {
        name,
        timestamp_ns,
        args,
        duration_ns: None,
        thread: 0,
        counter: false,
    });
    let apps = BTreeMap::new();
    let mut surfaces = Surfaces::from_samples(&samples, true, &apps);
    surfaces.write(&mut Vec::new(), 7, 0, None).unwrap()
}

#[test]
fn superseded_receipt_consumes_only_its_own_surface_delivery() {
    let superseded = response(1, 800_000, 6_000_000);
    assert_eq!(superseded.input, None);
    assert_eq!(superseded.device_delay, None);
    let unrelated = response(2, 800_000, 6_000_000);
    assert_eq!(unrelated.input, Some(800_000));
    assert_eq!(unrelated.device_delay, Some(100_000));
}

#[test]
fn response_window_includes_boundary_and_rejects_future_device_clock() {
    let future = response(2, 950_000, 250_000_000);
    assert_eq!(future.input, Some(900_000));
    assert_eq!(future.device_delay, None);
    assert_eq!(response(2, 800_000, 250_000_001).input, None);
}

fn device_of(dispatch_name: &'static str) -> Option<(Device, u64)> {
    let samples = [
        (dispatch_name, 900_000, [0, 9, 1, 800_000]),
        ("key-delivery-surface", 1_000_000, [1, 9, 0, 900_000]),
        ("pointer-delivery-surface", 1_000_000, [1, 9, 0, 900_000]),
        ("client-commit", 3_000_000, [1, 0, 0, 0]),
        ("surface-applied", 3_000_001, [1, 2, 3_000_000, 0]),
        ("frame-surface", 3_000_002, [7, 0, 1, 2]),
    ]
    .map(|(name, timestamp_ns, args)| sample(name, timestamp_ns, args));
    let apps = BTreeMap::new();
    let mut surfaces = Surfaces::from_samples(&samples, true, &apps);
    surfaces
        .write(&mut Vec::new(), 7, 0, None)
        .unwrap()
        .input_source
}

#[test]
fn the_dispatch_kind_names_the_input_device_type() {
    assert_eq!(device_of("key-dispatch"), Some((Device::Keyboard, 900_000)));
    assert_eq!(
        device_of("pointer-button-dispatch"),
        Some((Device::Mouse, 900_000))
    );
}

fn sample(name: &'static str, timestamp_ns: u64, args: [u64; 4]) -> Sample {
    Sample {
        name,
        timestamp_ns,
        args,
        duration_ns: None,
        thread: 0,
        counter: false,
    }
}

/// Frame 1 lists surface 1, frame 2 omits it, a commit arrives after frame 2 and frame 3 shows it.
fn hidden_then_shown(hide: bool) -> (String, Commits) {
    let shown = 1_500_000_000;
    let samples = [
        Some(sample("output-frame", 100, [1, 0, 16_000_000, 0])),
        Some(sample("frame-surface", 100, [1, 0, 1, 1])),
        Some(sample("output-frame", 200, [2, 0, 16_000_000, 0])),
        (!hide).then(|| sample("frame-surface", 200, [2, 0, 1, 1])),
        Some(sample("client-commit", 250, [1, 0, 0, 0])),
        Some(sample("surface-applied", 251, [1, 2, 250, 0])),
        Some(sample("output-frame", shown, [3, 0, 16_000_000, 0])),
        Some(sample("frame-surface", shown, [3, 0, 1, 2])),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let apps = BTreeMap::new();
    let mut surfaces = Surfaces::from_samples(&samples, true, &apps);
    let mut out = Vec::new();
    let commits = surfaces
        .write(&mut out, 3, 0, Some(shown + 1_000_000))
        .unwrap();
    (String::from_utf8(out).unwrap(), commits)
}

#[test]
fn commit_received_while_hidden_has_no_photon_latency() {
    let (json, commits) = hidden_then_shown(true);
    assert!(json.contains(r#""commit_while_hidden":true"#), "{json}");
    assert!(json.contains(r#""commit_to_photon_ns":null"#), "{json}");
    assert!(json.contains(r#""hidden_commits":1"#), "{json}");
    assert_eq!(commits.hidden, 1);
    assert_eq!(commits.oldest_received, None);
    assert_eq!(commits.longest_ready, None);
}

#[test]
fn commit_received_while_listed_keeps_its_latency() {
    let (json, commits) = hidden_then_shown(false);
    assert!(json.contains(r#""commit_while_hidden":false"#), "{json}");
    assert!(
        json.contains(r#""commit_to_photon_ns":1500999750"#),
        "{json}"
    );
    assert!(json.contains(r#""hidden_commits":0"#), "{json}");
    assert_eq!(commits.oldest_received, Some(250));
}

#[test]
fn delay_follows_selected_device() {
    let samples = [
        sample("key-dispatch", 90, [0, 9, 1, 10]),
        sample("key-delivery-surface", 91, [1, 9, 0, 90]),
        sample("pointer-button-dispatch", 100, [0, 8, 1, 99]),
        sample("pointer-delivery-surface", 101, [2, 8, 0, 100]),
        sample("client-commit", 110, [1, 0, 0, 0]),
        sample("client-commit", 111, [2, 0, 0, 0]),
        sample("surface-applied", 120, [1, 1, 110, 0]),
        sample("surface-applied", 121, [2, 1, 111, 0]),
        sample("frame-surface", 125, [7, 0, 1, 1]),
        sample("frame-surface", 125, [7, 0, 2, 1]),
    ];
    let ids = BTreeMap::new();
    let mut surfaces = Surfaces::from_samples(&samples, true, &ids);
    let commits = surfaces.write(&mut Vec::new(), 7, 0, Some(130)).unwrap();
    assert_eq!(commits.input_source, Some((Device::Mouse, 100)));
    assert_eq!(commits.device_delay, Some(1));
    assert!(crate::retention::priority("frame-surface"));
}

#[test]
fn coincident_inputs_do_not_guess_a_device() {
    let samples = [
        sample("key-dispatch", 90, [0, 9, 1, 80]),
        sample("pointer-dispatch", 90, [0, 9, 1, 85]),
        sample("key-delivery-surface", 91, [1, 9, 0, 90]),
        sample("client-commit", 100, [1, 0, 0, 0]),
        sample("surface-applied", 101, [1, 2, 100, 0]),
        sample("frame-surface", 102, [7, 0, 1, 2]),
    ];
    let apps = BTreeMap::new();
    let mut surfaces = Surfaces::from_samples(&samples, true, &apps);
    assert!(
        surfaces
            .write(&mut Vec::new(), 7, 0, None)
            .unwrap()
            .input_source
            .is_none()
    );
}
