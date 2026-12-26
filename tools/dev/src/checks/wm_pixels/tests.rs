use super::cargo::{TEST, judge};
use super::evidence::evidence;
use super::png::png;
use super::verify;
use crate::common::testing::TempDir;
use crate::common::zlib::crc32;
use std::path::Path;

fn env(key: &str) -> Option<String> {
    match key {
        "VK_DRIVER_FILES" => Some("/x.json".into()),
        "VK_LOADER_LAYERS_DISABLE" => Some("*".into()),
        _ => None,
    }
}

#[test]
fn failed_run_reports_cause_without_case_noise() {
    let tmp = TempDir::new("wm-pixels-fail");
    let run = |folder: &Path| -> Result<(), String> {
        std::fs::create_dir(folder).unwrap();

        Err("skipped test or Vulkan path".into())
    };
    let report = verify(&tmp.join("out"), &run, &env).unwrap();

    assert!(report.summary.contains("FAIL"));
    assert_eq!(
        report.failures,
        [
            "run-1: skipped test or Vulkan path",
            "run-2: skipped test or Vulkan path"
        ]
    );
}

#[test]
fn environment_and_empty_directory_are_required() {
    let tmp = TempDir::new("wm-pixels-env");
    let run = |_: &Path| Ok(());

    assert!(verify(&tmp.join("a"), &run, &|_| None).is_err());
    tmp.write("full/x", "");
    assert!(
        verify(&tmp.join("full"), &run, &env)
            .unwrap_err()
            .contains("must be empty")
    );
}

fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::from((body.len() as u32).to_be_bytes());
    let mut tail = kind.to_vec();
    tail.extend_from_slice(body);
    out.extend_from_slice(&tail);
    out.extend(crc32(&tail).to_be_bytes());

    out
}

/// A `width` x `height` RGB PNG whose single IDAT is stored (uncompressed) deflate.
fn image(width: u32, height: u32, pixel: u8) -> Vec<u8> {
    let mut rows = Vec::new();

    for _ in 0..height {
        rows.push(0);
        rows.extend(std::iter::repeat_n(pixel, width as usize * 3));
    }

    let mut zlib = vec![0x78, 1, 1];
    zlib.extend((rows.len() as u16).to_le_bytes());
    zlib.extend((!(rows.len() as u16)).to_le_bytes());
    zlib.extend(&rows);
    zlib.extend(crate::common::zlib::adler32(&rows).to_be_bytes());
    let mut head = Vec::from(width.to_be_bytes());
    head.extend(height.to_be_bytes());
    head.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();

    for (kind, body) in [(b"IHDR", head), (b"IDAT", zlib), (b"IEND", vec![])] {
        out.extend(chunk(kind, &body));
    }

    out
}

#[test]
fn png_accepts_valid_and_rejects_damaged_or_wrong_size() {
    let tmp = TempDir::new("wm-pixels-png");
    let good = tmp.write("expected.png", image(4, 3, 7));

    assert!(png(&good, 4, 3).is_ok());
    assert!(
        png(&good, 5, 3)
            .unwrap_err()
            .contains("unexpected dimensions")
    );
    let mut broken = image(4, 3, 7);
    let last = broken.len() - 1;
    broken[last] ^= 1;
    assert!(
        png(&tmp.write("bad.png", broken), 4, 3)
            .unwrap_err()
            .contains("invalid IEND")
    );
    assert!(
        png(&tmp.write("sig.png", b"nope"), 4, 3)
            .unwrap_err()
            .contains("signature")
    );
    assert!(
        png(&tmp.write("diff.png", image(4, 3, 1)), 4, 3)
            .unwrap_err()
            .contains("not black")
    );
    assert!(png(&tmp.write("diff.png", image(4, 3, 0)), 4, 3).is_ok());
}

#[test]
fn evidence_requires_matching_report_and_identical_images() {
    let tmp = TempDir::new("wm-pixels-evidence");
    let case = |report: &str, actual: u8| {
        tmp.write("window-gap/report.json", report);
        tmp.write("window-gap/expected.png", image(96, 96, 5));
        tmp.write("window-gap/actual.png", image(96, 96, actual));
        tmp.write("window-gap/diff.png", image(96, 96, 0));

        evidence(&tmp.join("window-gap"))
    };
    let ok =
        r#"{"case":"window-gap","width":96,"height":96,"changed_pixels":0,"first_mismatch":null}"#;

    assert!(case(ok, 5).is_ok());

    assert!(
        case(&ok.replace(r#","first_mismatch":null"#, ""), 5)
            .unwrap_err()
            .contains("first_mismatch")
    );
    assert!(case(ok, 6).unwrap_err().contains("differ"));
    assert!(
        case(&ok.replace("\"width\":96", "\"width\":95"), 5)
            .unwrap_err()
            .contains("expected width=96, received 95")
    );
    assert!(
        case(&ok.replace("window-gap\"", "other\""), 5)
            .unwrap_err()
            .contains("invalid case")
    );
    assert!(
        case(&ok.replace("null", "[1]"), 5)
            .unwrap_err()
            .contains("mismatch")
    );
    assert_eq!(
        evidence(&tmp.join("absent")).unwrap_err(),
        "missing case directory"
    );
}

#[test]
fn cargo_output_must_show_one_clean_pass() {
    let line = format!("test {TEST} ... ok\n");
    let done = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured\n";

    assert!(judge(&format!("WM pixel renderer: llvmpipe\n{line}{done}")).is_ok());
    assert!(judge(&format!("{line}{line}{done}")).is_err());
    assert!(
        judge(&format!("{line}skipped\n{done}"))
            .unwrap_err()
            .contains("skipped")
    );
    assert!(judge(&line).unwrap_err().contains("successful"));
    assert!(judge(done).unwrap_err().contains("missing"));
}
