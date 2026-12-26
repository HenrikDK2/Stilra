//! Offline ZeroTier directory fixtures.

use crate::directory::snapshot;
use crate::export::{MAX_INPUT, refresh};
use crate::json::Json;
use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const NETWORK: &str = "0123456789abcdef";
pub const DEVICE: &str = "0123456789";
const IP: &str = "192.0.2.1";
const UPDATED: i64 = 1_700_000_000;

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Scratch {
        let path =
            std::env::temp_dir().join(format!("zerotier-import-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();

        Scratch(path)
    }

    fn dir(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(&path).unwrap();

        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn parse(text: &str) -> Json {
    Json::parse(text.as_bytes()).unwrap()
}

pub fn shot(text: &str, provider: &str) -> Result<Vec<u8>, String> {
    snapshot(&parse(text), NETWORK, provider, UPDATED, 4_000_000_000)
        .map_err(|_| "invalid".to_string())
}

fn networks(provider: &str) -> Vec<(String, Json)> {
    vec![(NETWORK.to_string(), Json::Str(provider.to_string()))]
}

fn set_age(path: &Path, seconds: i64) {
    let time = UNIX_EPOCH + Duration::from_secs(u64::try_from(seconds).unwrap());
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

#[test]
fn only_authorized_virtual_fields_survive() {
    let extra = r#""physicalAddress":"private","identity":"private","lastSeenIp":"private","name":"Laptop""#;
    let rows = [
        (
            "central",
            format!(
                r#"{{"deviceId":"{DEVICE}","networkId":"{NETWORK}","status":"{{}}","ipv4Assignments":["{IP}"],"ipv6Assignments":["2001:db8::1"],"ipAssignment6plane":"2001:0db8:0:0:0:0:0:1","ipAssignmentRfc4193":"2001:db8::2",{extra}"#
            ),
            r#""status":"rejected""#,
            vec![IP, "2001:db8::1", "2001:db8::2"],
        ),
        (
            "legacy",
            format!(
                r#"{{"id":"{NETWORK}-{DEVICE}","networkId":"{NETWORK}","config":{{"id":"{DEVICE}","authorized":{{}},"ipAssignments":["{IP}"]}},{extra}"#
            ),
            r#""config":{"authorized":false}"#,
            vec![IP],
        ),
        (
            "controller",
            format!(
                r#"{{"nwid":"{NETWORK}","id":"{DEVICE}","address":"{DEVICE}","authorized":{{}},"ipAssignments":["{IP}"],{extra}"#
            ),
            r#""authorized":false"#,
            vec![IP],
        ),
    ];

    for (provider, template, denial, addresses) in rows {
        let open = if provider == "central" {
            "authorized"
        } else {
            "true"
        };
        let row = template.replacen("{}", open, 1);
        let hidden = format!(r#"{row},"hidden":true}}"#);
        let denied = format!(r#"{row},{denial}}}"#);
        let payload = shot(&format!("[{row}}},{hidden},{denied}]"), provider).unwrap();
        let text = String::from_utf8(payload).unwrap();
        let list = addresses
            .iter()
            .map(|ip| format!("\"{ip}\""))
            .collect::<Vec<_>>()
            .join(",");

        assert!(!text.contains("private"), "{provider}: {text}");
        assert_eq!(
            text,
            format!(
                r#"{{"networkId":"{NETWORK}","updatedAt":{UPDATED},"members":[{{"deviceId":"{DEVICE}","authorized":true,"addresses":[{list}],"name":"Laptop"}}]}}"#
            ),
            "{provider}"
        );
    }
}

#[test]
fn manual_snapshot_and_replacement() {
    let scratch = Scratch::new("manual");
    let (source, output) = (scratch.dir("source"), scratch.dir("output"));
    let path = source.join(format!("{NETWORK}.json"));
    let target = output.join(format!("{NETWORK}.json"));
    let data = format!(
        r#"{{"networkId":"{NETWORK}","updatedAt":{UPDATED},"members":[{{"deviceId":"{DEVICE}","authorized":true,"addresses":[]}}]}}"#
    );
    fs::write(&path, &data).unwrap();
    assert!(refresh(&networks("manual"), &source, &output).unwrap());
    assert_eq!(fs::read_to_string(&target).unwrap(), data);
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o640
    );

    let replacement = source.join("replacement");
    let renamed = data.replace("\"members\":[{", "\"members\":[{\"name\":\"New\",");
    fs::write(&replacement, &renamed).unwrap();
    fs::rename(&replacement, &path).unwrap();
    assert!(refresh(&networks("manual"), &source, &output).unwrap());
    assert_eq!(
        parse(&fs::read_to_string(&target).unwrap())
            .get("members")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        fs::read_to_string(&target)
            .unwrap()
            .contains(r#""name":"New""#)
    );

    fs::remove_file(&path).unwrap();
    assert!(refresh(&networks("manual"), &source, &output).unwrap());
    assert!(!target.exists());
    assert_eq!(
        fs::read_dir(&output).unwrap().count(),
        0,
        "no temporary files remain"
    );
}

#[test]
fn preserve_export_age_and_withdraw_invalid_snapshots() {
    let row = format!(r#"{{"nwid":"{NETWORK}","authorized":true,"address":"{DEVICE}"}}"#);
    let invalid = [
        format!(r#"{{"{DEVICE}":1}}"#),
        format!("[{row},{row}]"),
        format!("[{}]", row.replace(NETWORK, &"f".repeat(16))),
        format!("[{}]", row.replace('}', r#","ipAssignments":["invalid"]}"#)),
    ];

    for bad in invalid {
        let scratch = Scratch::new("age");
        let (source, output) = (scratch.dir("source"), scratch.dir("output"));
        let path = source.join(format!("{NETWORK}.json"));
        let target = output.join(format!("{NETWORK}.json"));
        fs::write(&path, format!("[{row}]")).unwrap();
        set_age(&path, UPDATED);

        for _ in 0..2 {
            assert!(refresh(&networks("controller"), &source, &output).unwrap());
            assert_eq!(
                parse(&fs::read_to_string(&target).unwrap()).get("updatedAt"),
                Some(&Json::Int(UPDATED))
            );
        }

        fs::write(&path, &bad).unwrap();
        assert!(
            !refresh(&networks("controller"), &source, &output).unwrap(),
            "{bad}"
        );
        assert!(!target.exists());
    }
}

#[test]
fn links_special_files_and_oversize_inputs_are_rejected() {
    let scratch = Scratch::new("files");
    let (source, output) = (scratch.dir("source"), scratch.dir("output"));
    let path = source.join(format!("{NETWORK}.json"));
    let real = scratch.0.join("real.json");
    fs::write(&real, "[]").unwrap();
    symlink(&real, &path).unwrap();
    assert!(!refresh(&networks("controller"), &source, &output).unwrap());

    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(!refresh(&networks("controller"), &source, &output).unwrap());

    fs::remove_dir(&path).unwrap();
    File::create(&path).unwrap().set_len(MAX_INPUT + 1).unwrap();
    assert!(!refresh(&networks("controller"), &source, &output).unwrap());

    fs::write(&path, "[]").unwrap();
    set_age(&path, UPDATED);
    assert!(refresh(&networks("controller"), &source, &output).unwrap());
}

#[test]
fn configuration_and_timestamps_are_validated() {
    let bad_network = vec![("ABCDEF0123456789".to_string(), Json::Str("manual".into()))];
    let scratch = Scratch::new("config");
    let (source, output) = (scratch.dir("source"), scratch.dir("output"));
    assert!(refresh(&bad_network, &source, &output).is_err());

    let future = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600;
    let manual = |updated: &str| {
        format!(r#"{{"networkId":"{NETWORK}","updatedAt":{updated},"members":[]}}"#)
    };

    assert!(shot(&manual("1700000000"), "manual").is_ok());

    for updated in [
        "1700000000.0",
        "true",
        "0",
        "-1",
        "\"1\"",
        "99999999999999999999",
    ] {
        assert!(shot(&manual(updated), "manual").is_err(), "{updated}");
    }

    assert!(
        shot("[]", "bogus").is_ok(),
        "an unknown format is only reached by a record"
    );
    assert!(shot(&format!("[{{\"networkId\":\"{NETWORK}\"}}]"), "bogus").is_err());
    assert!(
        snapshot(
            &parse("[]"),
            NETWORK,
            "controller",
            i64::try_from(future).unwrap(),
            i64::try_from(future).unwrap() - 1
        )
        .is_err()
    );
    assert!(shot(&format!(r#"[{{"nwid":"{NETWORK}","authorized":true,"address":"{DEVICE}","ipAssignments":["fe80::1%eth0"]}}]"#), "controller").is_err());
    assert!(shot(&format!(r#"[{{"nwid":"{NETWORK}","authorized":true,"address":"{DEVICE}","ipAssignments":["010.0.0.1"]}}]"#), "controller").is_err());
}

#[test]
fn failed_publish_still_withdraws_later_missing_exports() {
    let scratch = Scratch::new("independent");
    let (source, output) = (scratch.dir("source"), scratch.dir("output"));
    let file = format!("{NETWORK}.json");
    fs::create_dir(output.join(&file)).unwrap();
    fs::write(source.join(file), "[]").unwrap();
    let mut configured = networks("central");
    let other = "fedcba9876543210";
    configured.push((other.into(), Json::Str("central".into())));
    let stale = output.join(format!("{other}.json"));
    fs::write(&stale, "stale").unwrap();

    let error = refresh(&configured, &source, &output).unwrap_err();
    assert!(!error.contains(NETWORK));
    assert!(!stale.exists());
}

#[test]
fn snapshot_limit_counts_canonical_bytes_after_deduplication() {
    use crate::directory::MAX_OUTPUT;

    let input = |size| {
        let label = "A".repeat(size);
        format!(
            r#"[{{"deviceId":"{DEVICE}","networkId":"{NETWORK}","status":"authorized","name":"{label}","ipv6Assignments":["2001:db8::1","2001:db8:0::1"]}}]"#
        )
    };
    let padding = MAX_OUTPUT - shot(&input(1), "central").unwrap().len() + 1;
    assert_eq!(shot(&input(padding), "central").unwrap().len(), MAX_OUTPUT);
    assert!(shot(&input(padding + 1), "central").is_err());
}
