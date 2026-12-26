use super::{Capture, inspect, validate_node};
use crate::common::json::Json;
use crate::fixture_io::Scratch;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn selected(device: &str) -> String {
    format!(
        "wall=1 mono_ns=1 pid=7 level=Info component=wm category=renderer renderer=\"vulkan\" backend=\"headless\" device={} driver=123 loader=\"fixture-loader\" msg=Vulkan device selected\n",
        Json::Str(device.into()).write()
    )
}

#[test]
fn a_hardware_request_needs_observed_selection_not_a_requested_node() {
    let node = Some(Path::new("/dev/dri/renderD128"));
    let missing = inspect("requested renderer=vulkan\n", node);
    assert!(missing.error.is_some());
    assert_eq!(missing.json.get("hardware_verified").as_bool(), Some(false));
    let physical = inspect(&selected("AMD Radeon fixture"), node);
    assert!(physical.error.is_none());
    assert_eq!(physical.json.get("hardware_verified").as_bool(), Some(true));
    assert_eq!(
        physical.json.get("observed_device").as_str(),
        Some("AMD Radeon fixture")
    );
    assert_eq!(physical.json.get("observed_driver").as_str(), Some("123"));
}

#[test]
fn initialization_or_later_software_fallback_cannot_pass_as_hardware() {
    let node = Some(Path::new("/dev/dri/renderD128"));
    for name in [
        "llvmpipe (LLVM 20)",
        "Mesa LAVAPIPE",
        "GPU SwiftShader Device",
        "Vulkan ﬄ LLVMPipe",
    ] {
        assert!(inspect(&selected(name), node).error.is_some());
        assert!(inspect(&selected(name), None).error.is_none());
    }
    let fallback = concat!(
        "wall=1 mono_ns=1 pid=7 level=Warn component=wm category=renderer ",
        "msg=GPU Vulkan initialization failed: missing device; composing on lavapipe\n"
    );
    assert!(
        inspect(
            &(fallback.to_owned() + &selected("AMD Radeon fixture")),
            node
        )
        .error
        .is_some()
    );
    let recovery = selected("AMD Radeon fixture")
        + &selected("llvmpipe (LLVM 20)")
        + &selected("AMD Radeon fixture");
    assert!(inspect(&recovery, node).error.is_some());
    assert!(inspect(&recovery, None).error.is_some());
    let software = inspect(&selected("llvmpipe (LLVM 20)"), None);
    assert!(software.error.is_none());
    assert_eq!(
        software.json.get("hardware_verified").as_bool(),
        Some(false)
    );
}

#[test]
fn incomplete_selection_and_non_device_paths_are_explicit_failures() {
    let node = Some(Path::new("/dev/dri/renderD128"));
    let damaged = selected("AMD Radeon fixture").replace(" driver=123", "");
    assert!(inspect(&damaged, node).error.is_some());
    for driver in ["\"\"", "\"   \""] {
        let empty_driver =
            selected("AMD Radeon fixture").replace("driver=123", &format!("driver={driver}"));
        assert!(inspect(&empty_driver, node).error.is_some());
    }
    for device in ["", "   "] {
        assert!(inspect(&selected(device), node).error.is_some());
    }
    let lost = selected("AMD Radeon fixture")
        + "wall=1 mono_ns=1 pid=7 level=Warn component=wm category=logger dropped=3 msg=log queue full\n";
    assert!(inspect(&lost, node).error.is_some());
    let root = Scratch::new("render-node").unwrap();
    assert!(validate_node(&root.path().join("missing")).is_err());
    let regular = root.path().join("regular");
    fs::write(&regular, "not a device").unwrap();
    assert!(validate_node(&regular).is_err());
}

#[test]
fn an_unclosed_log_writer_times_out_and_cannot_verify_a_hardware_run() {
    let root = Scratch::new("renderer-unclosed").unwrap();
    let mut child = Command::new("sleep")
        .arg("30")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let capture = Capture::read(child.stdout.take().unwrap(), root.path()).unwrap();
    let start = Instant::now();
    let error = capture.finish_wait(Duration::from_millis(10)).unwrap_err();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    let incomplete = inspect(
        &selected("AMD Radeon fixture"),
        Some(Path::new("/dev/dri/renderD128")),
    )
    .incomplete(error);
    assert!(incomplete.error.is_some());
    assert_eq!(
        incomplete.json.get("hardware_verified").as_bool(),
        Some(false)
    );
}
