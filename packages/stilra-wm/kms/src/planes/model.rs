//! The fake plane model behind `--planes` on the headless backend.
//!
//! `--planes default` models a typical desktop GPU: a primary and one overlay plane for
//! LINEAR XR24, AR24, XR30 and AR30 (the overlay also scales and takes NV12), and a
//! 64x64 AR24 cursor plane. Comma-separated keys change the defaults:
//! `overlays=N` (0..=4), `cursor=off|SIZE`, `primary=FMT+FMT`, `noscale`, `blend` (overlays blend
//! per-pixel alpha) and `tiled` (planes accept every modifier of their formats).
use super::{Format, MAX_OVERLAYS, PlaneCaps, PlaneModel};

const SCANOUT_FORMATS: [&[u8; 4]; 4] = [b"XR24", b"AR24", b"XR30", b"AR30"];

const CURSOR_SIZE: i32 = 64;

/// Largest plane destination; covers every headless output size.
const MAX_PLANE_SIZE: (i32, i32) = (8192, 8192);

fn linear_formats(fourccs: &[&[u8; 4]]) -> Vec<Format> {
    fourccs
        .iter()
        .map(|fourcc| Format::linear(fourcc))
        .collect()
}

fn overlay_caps(scale: bool, blend: bool) -> PlaneCaps {
    let mut formats = linear_formats(&SCANOUT_FORMATS);
    formats.push(Format::linear(b"NV12"));
    formats.push(Format::linear(b"P010"));

    PlaneCaps {
        yuv: Some((super::Coefficients::Bt601, super::Range::Limited)),
        formats,
        scale,
        max_size: MAX_PLANE_SIZE,
        shm: true,
        blend,
    }
}

fn cursor_caps(size: i32) -> PlaneCaps {
    PlaneCaps {
        yuv: None,
        formats: linear_formats(&[b"AR24"]),
        scale: false,
        max_size: (size, size),
        shm: true,
        blend: false,
    }
}

fn parse_fourcc(text: &str) -> Result<[u8; 4], String> {
    text.as_bytes()
        .try_into()
        .map_err(|_| format!("expected a four-letter format code, got {text:?}"))
}

impl std::str::FromStr for PlaneModel {
    type Err = String;

    fn from_str(spec: &str) -> Result<Self, String> {
        let mut overlays = 1;
        let mut scale = true;
        let mut any_modifier = false;
        let mut blend = false;
        let mut cursor = Some(CURSOR_SIZE);
        let mut primary = linear_formats(&SCANOUT_FORMATS);

        for key in spec.split(',').filter(|key| *key != "default") {
            match key.split_once('=') {
                Some(("overlays", count)) => {
                    overlays = count.parse().map_err(|_| "expected overlays=N")?;

                    if overlays > MAX_OVERLAYS {
                        return Err(format!("at most {MAX_OVERLAYS} overlay planes"));
                    }
                }
                Some(("cursor", "off")) => cursor = None,
                Some(("cursor", size)) => {
                    cursor = Some(size.parse().map_err(|_| "expected cursor=off|SIZE")?);
                }
                Some(("primary", formats)) => {
                    primary = formats
                        .split('+')
                        .map(|fourcc| parse_fourcc(fourcc).map(|code| Format::linear(&code)))
                        .collect::<Result<_, _>>()?;
                }
                None if key == "noscale" => scale = false,
                None if key == "tiled" => any_modifier = true,
                None if key == "blend" => blend = true,
                _ => return Err(format!("unknown --planes key {key:?}")),
            }
        }

        Ok(Self {
            primary: PlaneCaps {
                yuv: None,
                formats: primary,
                scale: false,
                max_size: MAX_PLANE_SIZE,
                shm: true,
                blend: false,
            },
            overlays: (0..overlays).map(|_| overlay_caps(scale, blend)).collect(),
            cursor: cursor.map(cursor_caps),
            rejected: Vec::new(),
            rejected_surfaces: Vec::new(),
            cursor_refused_frame: false,
            any_modifier,
        })
    }
}
