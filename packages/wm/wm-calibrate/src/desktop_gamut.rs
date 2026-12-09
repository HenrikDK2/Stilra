//! The desktop's SDR gamut options, read from the running compositor.
//!
//! The SDR-match preview must convert like the desktop does: with `sdr-gamut = native`
//! SDR content takes the panel's EDID primaries, otherwise colorimetric sRGB plus
//! `vividness`. The panel primaries are not in the color-management protocol, so they
//! come from `stilra hdr status --verbose` on the control socket; any failure leaves
//! the colorimetric defaults.

use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

use stilra_color::Options;

fn socket() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("STILRA_CTL") {
        return Some(path.into());
    }

    let display = PathBuf::from(std::env::var_os("WAYLAND_DISPLAY")?);

    if display.is_absolute() {
        return Some(format!("{}.stilra-ctl", display.display()).into());
    }

    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;

    Some(PathBuf::from(runtime).join(format!("{}.stilra-ctl", display.display())))
}

fn status() -> Option<String> {
    let mut stream = UnixStream::connect(socket()?).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    writeln!(stream, "hdr status --verbose").ok()?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).ok()?;

    reply.strip_prefix("ok ").map(str::to_owned)
}

/// `(0.6800,0.3200)` pairs after `edid primaries`, as red, green, blue, white xy.
fn primaries(line: &str) -> Option<[[f32; 2]; 4]> {
    let mut points = line
        .strip_prefix("edid primaries ")?
        .split(['R', 'G', 'B', 'W'])
        .filter_map(|part| {
            let (x, y) = part
                .trim()
                .strip_prefix('(')?
                .strip_suffix(')')?
                .split_once(',')?;

            Some([x.parse().ok()?, y.parse().ok()?])
        });

    Some([
        points.next()?,
        points.next()?,
        points.next()?,
        points.next()?,
    ])
}

/// Options for the preview from the verbose status text.
pub fn parse(status: &str) -> Options {
    let mut options = Options::default();
    let mut native = false;

    for line in status.lines().map(str::trim) {
        if let Some(gamut) = line.strip_prefix("gamut ") {
            native = gamut == "native";
        } else if let Some(percent) = line.strip_prefix("vividness ") {
            let percent: f32 = percent.trim_end_matches('%').parse().unwrap_or(0.);
            options.vividness = percent / 100.;
        } else if let Some(points) = primaries(line) {
            options.native = Some(points);
        }
    }

    if !native {
        options.native = None;
    }

    options
}

pub fn options() -> Options {
    status().map_or_else(Options::default, |text| parse(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = "WM-1: mode=HDR white=400 nits (source edid)\n\
        edid primaries R(0.6800,0.3200) G(0.2650,0.6900) B(0.1500,0.0600) W(0.3127,0.3290)\n\
        gamut native\nvividness 20%\n";

    #[test]
    fn native_gamut_takes_the_panel_primaries() {
        let options = parse(STATUS);

        assert_eq!(
            options.native,
            Some([[0.68, 0.32], [0.265, 0.69], [0.15, 0.06], [0.3127, 0.329]])
        );
        assert!((options.vividness - 0.2).abs() < 1e-6);
    }

    #[test]
    fn srgb_gamut_or_unreadable_status_stays_colorimetric() {
        let srgb = STATUS.replace("gamut native", "gamut srgb (edid invalid)");

        assert_eq!(parse(&srgb).native, None);
        assert_eq!(parse("garbage").native, None);
    }
}
