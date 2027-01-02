//! Exact screenshot comparisons and optional PNG evidence.

use std::{fs, path::Path};
use stilra_image::Image;

/// Assert exact equality of tightly packed BGRA frames, including alpha.
/// With STILRA_PIXEL_DIR set, retain both frames, a mismatch mask and a
/// JSON report under a unique case name (ASCII letters, digits, '-' or '_').
#[track_caller]
pub(super) fn assert_pixels(case: &str, width: u32, height: u32, expected: &[u8], actual: &[u8]) {
    let root = std::env::var_os("STILRA_PIXEL_DIR");
    compare(
        case,
        width,
        height,
        expected,
        actual,
        root.as_deref().map(Path::new),
    );
}

#[track_caller]
fn compare(
    case: &str,
    width: u32,
    height: u32,
    expected: &[u8],
    actual: &[u8],
    root: Option<&Path>,
) {
    assert!(
        !case.is_empty()
            && case
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
        "invalid pixel case name {case:?}"
    );
    let size = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .filter(|size| *size > 0)
        .expect("nonempty BGRA frame with representable size");
    assert_eq!(expected.len(), size, "{case} expected BGRA length");
    assert_eq!(actual.len(), size, "{case} actual BGRA length");

    let expected = expected.as_chunks::<4>().0;
    let actual = actual.as_chunks::<4>().0;
    let mut changed_pixels = 0_usize;
    let mut first = None;
    for (index, (before, after)) in expected.iter().zip(actual).enumerate() {
        if before != after {
            changed_pixels += 1;
            let x = index % width as usize;
            let y = index / width as usize;
            first.get_or_insert((x, y, before, after));
        }
    }

    if let Some(root) = root {
        assert!(!root.as_os_str().is_empty(), "empty STILRA_PIXEL_DIR");
        let dir = root.join(case);
        fs::create_dir_all(&dir)
            .unwrap_or_else(|error| panic!("create {}: {error}", dir.display()));
        let save = |name: &str, pixels| {
            write_png(
                &dir.join(name),
                &Image {
                    width: width as usize,
                    height: height as usize,
                    pixels,
                },
            );
        };
        save(
            "expected.png",
            expected.iter().copied().map(u32::from_le_bytes).collect(),
        );
        save(
            "actual.png",
            actual.iter().copied().map(u32::from_le_bytes).collect(),
        );
        let mask = expected.iter().zip(actual).map(|(before, after)| {
            if before == after {
                0xff000000
            } else {
                0xffff00ff
            }
        });
        save("diff.png", mask.collect());

        let mismatch = match first {
            None => "null".to_owned(),
            Some((x, y, before, after)) => {
                format!(r#"{{"x":{x},"y":{y},"expected_bgra":{before:?},"actual_bgra":{after:?}}}"#)
            }
        };
        let report = format!(
            r#"{{"case":"{case}","width":{width},"height":{height},"changed_pixels":{changed_pixels},"first_mismatch":{mismatch}}}"#
        );
        fs::write(dir.join("report.json"), report)
            .unwrap_or_else(|error| panic!("write report in {}: {error}", dir.display()));
    }

    if let Some((x, y, before, after)) = first {
        panic!(
            "{case}: changed pixels: {changed_pixels}, first at ({x}, {y}): expected BGRA {before:?}, actual {after:?}"
        );
    }
}

fn write_png(path: &Path, image: &Image) {
    let png = stilra_image::Png::encode(image).expect("encode pixel evidence");
    fs::write(path, png).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

#[cfg(feature = "unit-tests")]
pub(crate) mod tests {
    use super::*;
    use stilra_test::Sandbox;

    #[stilra_unit::test]
    fn exact_match_retains_evidence() {
        let root = Sandbox::new("pixels");
        let pixel = [1, 2, 3, 4];
        compare("same", 1, 1, &pixel, &pixel, Some(root.path()));
        let report = fs::read_to_string(root.join("same/report.json")).unwrap();
        assert_eq!(
            report,
            r#"{"case":"same","width":1,"height":1,"changed_pixels":0,"first_mismatch":null}"#
        );
        for name in ["expected.png", "actual.png", "diff.png"] {
            let bytes = fs::read(root.join("same").join(name)).unwrap();
            let image = stilra_image::decode(&bytes).unwrap();
            let value = if name == "diff.png" {
                0xff000000
            } else {
                0x04030201
            };
            assert_eq!(image.pixels, [value]);
        }
    }

    #[stilra_unit::test]
    fn count_pixels_and_mark_alpha_only_change() {
        let root = Sandbox::new("pixels");
        let mut actual = [0; 24];
        actual[19] = 1;
        actual[20..].fill(255);
        let failure = std::panic::catch_unwind(|| {
            compare("change", 3, 2, &[0; 24], &actual, Some(root.path()));
        })
        .unwrap_err();
        let message = failure.downcast_ref::<String>().unwrap();
        assert!(message.contains("changed pixels: 2, first at (1, 1)"));
        let report = fs::read_to_string(root.join("change/report.json")).unwrap();
        assert_eq!(
            report,
            r#"{"case":"change","width":3,"height":2,"changed_pixels":2,"first_mismatch":{"x":1,"y":1,"expected_bgra":[0, 0, 0, 0],"actual_bgra":[0, 0, 0, 1]}}"#
        );
        let mask = fs::read(root.join("change/diff.png")).unwrap();
        let image = stilra_image::decode(&mask).unwrap();
        assert_eq!(&image.pixels[..4], &[0xff000000; 4]);
        assert_eq!(&image.pixels[4..], &[0xffff00ff; 2]);
    }

    #[stilra_unit::test]
    #[should_panic(expected = "changed pixels: 1")]
    fn one_byte_is_enough() {
        compare("blue", 1, 1, &[0; 4], &[1, 0, 0, 0], None);
    }

    #[stilra_unit::test]
    #[should_panic(expected = "actual BGRA length")]
    fn truncated_frame() {
        compare("short", 1, 1, &[0; 4], &[0; 3], None);
    }

    #[stilra_unit::test]
    #[should_panic(expected = "nonempty BGRA")]
    fn empty_frame() {
        compare("empty", 0, 1, &[], &[], None);
    }

    #[stilra_unit::test]
    #[should_panic(expected = "create ")]
    fn missing_evidence_fails_even_for_equal_frames() {
        let root = Sandbox::new("pixels");
        fs::write(root.join("blocked"), []).unwrap();
        compare("blocked", 1, 1, &[0; 4], &[0; 4], Some(root.path()));
    }
}
