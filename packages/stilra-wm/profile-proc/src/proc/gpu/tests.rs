#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::os::unix::fs::symlink;
use stilra_os_files::file_tree::Stage;

struct Fixture(Stage);

impl Fixture {
    fn new() -> Self {
        let stage = Stage::with_prefix(&std::env::temp_dir(), ".stilra-fdinfo-").unwrap();
        fs::create_dir_all(stage.path().join("fd")).unwrap();
        fs::create_dir_all(stage.path().join("fdinfo")).unwrap();
        Self(stage)
    }

    fn fd(&self, number: &str, text: Option<&str>) {
        symlink("/dev/dri/renderD128", self.0.path().join("fd").join(number)).unwrap();
        if let Some(text) = text {
            fs::write(self.0.path().join("fdinfo").join(number), text).unwrap();
        }
    }

    fn read(&self) -> Observation {
        let (paths, complete) = descriptors(self.0.path());
        observe(self.0.path(), &paths, complete)
    }
}

fn info(device: &str, value: &str) -> String {
    format!("drm-driver: test\ndrm-pdev: {device}\ndrm-client-id: 7\ndrm-resident-vram: {value}\n")
}

#[test]
fn duplicated_descriptors_are_one_device_client_observation() {
    let fixture = Fixture::new();
    fixture.fd("1", Some(&info("0000:01:00.0", "9")));
    fixture.fd("2", Some(&info("0000:01:00.0", "99")));
    let result = fixture.read();
    assert_eq!(
        result.memory.get("0000:01:00.0/7/drm-resident-vram"),
        Some(&Value::Int(9))
    );
    assert_eq!(result.coverage["client_count"], Value::Int(1));
    assert_eq!(result.coverage["clients"][0]["fds"].items().len(), 2);
    assert_eq!(
        result.coverage["clients"][0]["raw"][3]["value"].s().trim(),
        "9"
    );
}

#[test]
fn equal_client_numbers_on_two_devices_remain_distinct() {
    let fixture = Fixture::new();
    fixture.fd("1", Some(&info("0000:01:00.0", "4 KiB")));
    fixture.fd("2", Some(&info("0000:02:00.0", "5 KiB")));
    let result = fixture.read();
    assert_eq!(result.memory.len(), 2);
    assert_eq!(result.coverage["client_count"], Value::Int(2));
    assert_eq!(
        result.memory.get("0000:01:00.0/7/drm-resident-vram"),
        Some(&Value::Int(4096))
    );
    assert_eq!(
        result.memory.get("0000:02:00.0/7/drm-resident-vram"),
        Some(&Value::Int(5120))
    );
}

#[test]
fn global_clients_keep_the_device_unknown_instead_of_using_a_driver_name() {
    let fixture = Fixture::new();
    let info = "drm-driver: panfrost\ndrm-client-id: 42\ndrm-resident-memory: 12\n";
    fixture.fd("1", Some(info));
    fixture.fd("2", Some(info));
    let result = fixture.read();
    assert_eq!(
        result.memory.get("global/42/drm-resident-memory"),
        Some(&Value::Int(12))
    );
    assert_eq!(result.coverage["client_count"], Value::Int(1));
    assert!(result.coverage["clients"][0]["device"].is_null());
    assert_eq!(
        result.coverage["clients"][0]["identity_scope"].s(),
        "global_client"
    );
    assert_eq!(result.coverage["status"].s(), "partial");
}

#[test]
fn missing_identity_and_unreadable_fdinfo_are_explicit_partial_evidence() {
    let fixture = Fixture::new();
    fixture.fd("1", Some("drm-driver: test\ndrm-resident-vram: 8\n"));
    fixture.fd("2", None);
    let result = fixture.read();
    assert!(result.memory.is_empty());
    assert_eq!(result.coverage["status"].s(), "partial");
    assert_eq!(result.coverage["client_count"], Value::Int(0));
    assert_eq!(result.coverage["clients"].items().len(), 2);
    assert!(result.coverage["clients"][0]["client_id"].is_null());
    assert!(
        result.coverage["reasons"]
            .items()
            .iter()
            .any(|reason| reason.s() == "fdinfo_unavailable")
    );
    assert!(
        result.coverage["memory"]
            .items()
            .iter()
            .any(|row| row["bytes"] == Value::Int(8) && row["status"].s() == "partial")
    );
}

#[test]
fn overflow_and_missing_inventory_do_not_become_zero_memory() {
    let fixture = Fixture::new();
    fixture.fd("1", Some(&info("0000:01:00.0", "18446744073709551615 KiB")));
    let result = fixture.read();
    assert!(
        result
            .memory
            .get("0000:01:00.0/7/drm-resident-vram")
            .unwrap()
            .is_null()
    );
    assert_eq!(result.coverage["status"].s(), "unavailable");
    let absent = observe(&fixture.0.path().join("absent"), &[], false);
    assert_eq!(absent.coverage["status"].s(), "unavailable");
    assert!(
        absent.coverage["reasons"]
            .items()
            .iter()
            .any(|reason| reason.s() == "fd_inventory_unavailable")
    );
}

#[test]
fn malformed_pci_identity_cannot_contaminate_a_valid_client() {
    let fixture = Fixture::new();
    fixture.fd("1", Some(&info("0000:01:00.0", "4")));
    fixture.fd("2", Some(&info("0000:01:20.8", "900")));
    let result = fixture.read();
    assert_eq!(result.memory.len(), 1);
    assert_eq!(
        result.memory.get("0000:01:00.0/7/drm-resident-vram"),
        Some(&Value::Int(4))
    );
    assert_eq!(result.coverage["status"].s(), "partial");
    assert_eq!(
        result.coverage["clients"][1]["identity_scope"].s(),
        "unavailable"
    );
    assert!(result.coverage["clients"][1]["device"].is_null());
}

#[test]
fn engine_without_memory_is_observed() {
    let fixture = Fixture::new();
    fixture.fd("1",Some("drm-driver: test\ndrm-pdev: 0000:01:00.0\ndrm-client-id: 7\ndrm-engine-render: 123 ns\n"));
    let result = fixture.read();
    assert_eq!(result.coverage["engine_status"].s(), "observed");
    assert_eq!(result.coverage["memory_status"].s(), "unavailable");
    assert_eq!(result.coverage["status"].s(), "partial");
}
