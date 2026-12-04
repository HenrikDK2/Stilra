mod discover;
mod inputs;
pub(super) use inputs::readable_inputs;
use std::path::PathBuf;
use wm_sys::drm::{Card, Connector, Mode};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const FORMAT: u32 = u32::from_le_bytes(*b"XR24");
#[derive(Default)]
pub struct Options {
    pub card: Option<PathBuf>,
    pub output: Option<String>,
    pub mode: Option<String>,
    pub vrr: Option<String>,
    pub hdr: bool,
    pub dry: bool,
}
pub struct Plan {
    pub card: Card,
    pub crtc: u32,
    pub pipe: u32,
    pub hdr_metadata: Option<[u8; 32]>,
    pub plane: u32,
    pub cursor: Option<u32>,
    pub mode: Mode,
    pub floor: u16,
    pub policy: String,
    pub props: Vec<(u32, String, u32, u64)>,
}
fn hz(m: &Mode) -> f64 {
    f64::from(m.clock) * 1000.0 / f64::from(m.htotal) / f64::from(m.vtotal)
        * if m.flags & 16 != 0 { 2.0 } else { 1.0 }
        / if m.flags & 32 != 0 { 2.0 } else { 1.0 }
        / f64::from(m.vscan.max(1))
}
fn select(
    modes: &[Mode],
    caps: Option<&wm_display::Capabilities>,
    spec: Option<&str>,
) -> Result<Mode> {
    if let Some(spec) = spec {
        let (size, h) = spec.split_once('@').ok_or("expected WxH@Hz")?;
        let (w, y) = size.split_once('x').ok_or("expected WxH@Hz")?;
        let (w, y, h) = (w.parse::<u16>()?, y.parse::<u16>()?, h.parse::<f64>()?);
        return modes
            .iter()
            .filter(|m| m.hdisplay == w && m.vdisplay == y && (hz(m) - h).abs() < 0.51)
            .min_by(|a, b| (hz(a) - h).abs().total_cmp(&(hz(b) - h).abs()))
            .copied()
            .ok_or_else(|| "requested mode unavailable".into());
    }
    let preferred = caps
        .into_iter()
        .flat_map(|c| &c.modes)
        .filter(|m| m.preferred_by.contains(&wm_display::Source::DisplayId))
        .find_map(|m| {
            modes.iter().find(|k| {
                u32::from(k.hdisplay) == m.timing.width
                    && u32::from(k.vdisplay) == m.timing.height
                    && (hz(k) - m.timing.refresh_hz()).abs() < 0.1
            })
        });
    preferred
        .or_else(|| modes.iter().find(|m| m.mode_type & 8 != 0))
        .or(modes.first())
        .copied()
        .ok_or_else(|| "no modes".into())
}
impl Plan {
    pub fn refresh_mhz(&self) -> i32 {
        (hz(&self.mode) * 1000.).round() as i32
    }
}

fn connector_name(c: &Connector) -> String {
    let types = [
        "Unknown",
        "VGA",
        "DVI-I",
        "DVI-D",
        "DVI-A",
        "Composite",
        "SVIDEO",
        "LVDS",
        "Component",
        "DIN",
        "DP",
        "HDMI-A",
        "HDMI-B",
        "TV",
        "eDP",
        "Virtual",
        "DSI",
        "DPI",
        "Writeback",
        "SPI",
        "USB",
    ];
    format!(
        "{}-{}",
        types.get(c.kind as usize).unwrap_or(&"Unknown"),
        c.index
    )
}
