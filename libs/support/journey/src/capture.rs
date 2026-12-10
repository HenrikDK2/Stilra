//! Expectations for HDR and capture cases, computed independently of the compositor:
//! the headless fixture EDID, the SDR-to-PQ transform the compositor must reproduce,
//! the HDR report's `name: value` lines, and the fixture monitor files.
//!
//! The fixture display and the PQ math are [`hdr`]'s (re-exported here); numeric
//! expectations live there and in the cases, nothing visual is stored.

use crate::hdr;
use std::path::PathBuf;

pub use hdr::{PRIMARIES, WHITE, g9_edid, ideal, install_edid, pq_code, pq_exact};

/// Monitor id of [`edid`] on output WM-1.
pub const STL_ID: &str = "STL-0000-WM-1";
/// Monitor id of [`g9_edid`] on output WM-1.
pub const SAM_ID: &str = "SAM-0000-WM-1";

/// The headless HDR fixture EDID ([`hdr::edid`] of the fixture [`PRIMARIES`]).
pub fn edid() -> Vec<u8> {
    hdr::edid(&PRIMARIES)
}

/// `$XDG_CONFIG_HOME/stilra/<name>` of the case environment.
pub fn config_file(name: &str) -> PathBuf {
    let home = std::env::var_os("XDG_CONFIG_HOME").expect("case XDG_CONFIG_HOME");
    PathBuf::from(home).join("stilra").join(name)
}

/// `$XDG_STATE_HOME/stilra/monitors/<id>`: the per-monitor state file.
pub fn monitor_state(id: &str) -> PathBuf {
    let home = std::env::var_os("XDG_STATE_HOME").expect("case XDG_STATE_HOME");
    PathBuf::from(home).join("stilra/monitors").join(id)
}

/// The harness config plus HDR on WM-1 and `output` lines (` sdr-gamut = native`).
pub fn hdr_config(hdr: bool, output: &str) -> String {
    hdr::config(Some(if hdr { "yes" } else { "no" }), output, "")
}

/// The value of the `name: value` line of a report.
pub fn field<'a>(report: &'a str, name: &str) -> &'a str {
    let prefix = format!("{name}: ");
    report
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("{name} missing from report:\n{report}"))
}

/// Rounded PQ codes of an sRGB code triple on the fixture (400 nit white).
pub fn expected(rgb: [u8; 3], native: bool) -> [u16; 3] {
    hdr::encode(rgb, native, WHITE)
}

/// One image of an Xcursor file: opaque pixels as `(dx, dy, [r, g, b])` from the hotspot.
pub struct Sprite {
    pub nominal: u32,
    pub opaque: Vec<(i32, i32, [u8; 3])>,
}

/// The `cursors` directory of the Sunity theme on `XCURSOR_PATH` (the session default).
pub fn cursor_theme() -> PathBuf {
    let paths = std::env::var("XCURSOR_PATH").expect("XCURSOR_PATH names the cursor themes");
    paths
        .split(':')
        .map(|root| PathBuf::from(root).join("Sunity-cursors/cursors"))
        .find(|dir| dir.is_dir())
        .unwrap_or_else(|| panic!("no Sunity-cursors theme on XCURSOR_PATH {paths}"))
}

/// Every image of the first of `names` the theme has (pointer_feedback.py cursor_image).
pub fn sprites(names: &[&str]) -> Vec<Sprite> {
    let root = cursor_theme();
    let Some(path) = names
        .iter()
        .map(|name| root.join(name))
        .find(|path| path.is_file())
    else {
        return Vec::new();
    };
    let data = std::fs::read(&path).expect("read the cursor file");
    let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    assert_eq!(&data[..4], b"Xcur", "{}", path.display());
    let (header, count) = (word(4) as usize, word(12) as usize);
    let mut sprites = Vec::new();

    for index in 0..count {
        let entry = header + 12 * index;

        if word(entry) != 0xFFFD_0002 {
            continue;
        }

        let at = word(entry + 8) as usize;
        let (size, width, height) = (word(at) as usize, word(at + 16), word(at + 20));
        let (hot_x, hot_y) = (word(at + 24) as i32, word(at + 28) as i32);
        let opaque = (0..width * height)
            .filter_map(|pixel| {
                let argb = word(at + size + 4 * pixel as usize);
                let [blue, green, red, alpha] = argb.to_le_bytes();
                let (col, row) = ((pixel % width) as i32, (pixel / width) as i32);

                (alpha == 255).then_some((col - hot_x, row - hot_y, [red, green, blue]))
            })
            .collect();
        sprites.push(Sprite {
            nominal: word(entry + 4),
            opaque,
        });
    }

    sprites
}

/// Every channel of `got` within `tolerance` codes of `want`.
pub fn near(got: [u16; 3], want: [u16; 3], tolerance: u16) -> bool {
    got.iter()
        .zip(want)
        .all(|(got, want)| got.abs_diff(want) <= tolerance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_is_the_400_nit_code() {
        // 400 nits is PQ code 668 of 1023 (hdr_sdr_match.py: pq_code(400)).
        assert_eq!(pq_code(WHITE), 668);
        assert_eq!(expected([255; 3], true), [668; 3]);
        assert_eq!(expected([255; 3], false), [668; 3]);
        assert_ne!(expected([255, 0, 0], true), expected([255, 0, 0], false));
    }

    #[test]
    fn edids_are_valid_blocks() {
        for raw in [edid(), g9_edid()] {
            assert_eq!(raw.len(), 256);

            for block in raw.chunks(128) {
                assert_eq!(block.iter().fold(0u8, |s, b| s.wrapping_add(*b)), 0);
            }
        }
    }
}
