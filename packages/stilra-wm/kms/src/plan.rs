pub mod configured;
mod discover;
pub(crate) mod gamma;
pub mod hdr;
mod hdr_request;
#[cfg(test)]
mod hdr_tests;
mod inputs;
mod layout;
pub(crate) mod matrix;
#[cfg(test)]
mod mode_tests;
mod report;
mod restore;
pub mod rotation;
mod snapshot;
pub mod vrr;
pub use discover::{Dark, Found, Wanted};
pub use inputs::{ReadableInput, open_new_inputs, readable_inputs};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use stilra_sys_display::drm::{Card, Connector, Mode};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const FORMAT: u32 = u32::from_le_bytes(*b"XR24");
#[derive(Default)]
pub struct Options {
    pub card: Option<PathBuf>,
    pub output: Option<String>,
    pub mode: Option<String>,
    pub vrr: Option<String>,
    vrr_policy: Option<vrr::Policy>,
    vrr_default: wm_settings::config::Vrr,
    pub hdr: bool,
    /// `--hdr on|off` as given; `None` leaves KMS to config and the EDID.
    pub hdr_flag: Option<bool>,
    /// `stilra hdr on|auto|off` by connector: wins over config and `--hdr`; never written
    /// to disk.
    pub runtime_hdr: BTreeMap<String, wm_settings::config::HdrMode>,
    /// `output { hdr }` of the loaded config: the default of outputs without their own.
    pub hdr_global: Option<wm_settings::config::HdrMode>,
    /// `hdr = auto`: the connectors that signal HDR because HDR content is visible.
    pub hdr_engaged: BTreeSet<String>,
    /// EDID descriptions of the connectors that have entered the session.
    monitor_descriptions: BTreeMap<String, String>,
    /// A plan under test asks for this instead of what the settings resolve to.
    hdr_candidate: Option<hdr::Request>,
    pub dry: bool,
    /// Running backend name (set by `configure`).
    pub backend: String,
    pub snapshot: Option<PathBuf>,
    pub fake: Option<super::scanout::FakeDevice>,
    pub scanout: bool,
    /// Color tuning of the config, for the planned gamma table.
    pub tuning: wm_settings::config::ColorTuning,
    pub named: Vec<wm_settings::config::NamedOutput>,
    scale_120: u32,
    pub overrides: stilra_display::Overrides,
}

impl Options {
    fn hdr_overrides(&mut self, config: &wm_settings::config::Config) {
        self.overrides.peak_nits = config.peak_nits;
        self.overrides.min_nits = config.min_nits;
        self.overrides.reference_white_nits = config.color.reference_white.map(f64::from);
        self.overrides.unknown_light_levels =
            config.color.metadata == wm_settings::config::HdrMetadata::None;
        self.overrides.content_light_levels =
            config.color.metadata == wm_settings::config::HdrMetadata::Content;
    }

    pub fn configure(&mut self, backend: &str, config: &wm_settings::config::Config) -> Result<()> {
        self.named.clone_from(&config.named_outputs);
        self.hdr_global = config.hdr;
        self.backend = backend.to_owned();
        self.scale_120 = config.scale_120.unwrap_or(120);
        self.tuning = config.color.clone();
        self.vrr_policy = self.vrr.as_deref().map(vrr::Policy::cli).transpose()?;
        self.vrr_default = config.vrr;
        self.hdr_overrides(config);

        if self.snapshot.is_some() && !self.dry {
            return Err("--kms-snapshot requires --dry-run".into());
        }

        if self.dry && backend != "kms" {
            return Err("--dry-run requires --backend kms".into());
        }

        Ok(())
    }
}

#[derive(Clone)]
pub struct Plan {
    pub card: Card,
    pub crtc: u32,
    pub pipe: u32,
    pub connector: u32,
    /// DRM connector name, e.g. `DP-1`.
    pub name: String,
    pub color: hdr::ConnectorPlan,
    pub previous_metadata: Option<Vec<u8>>,
    /// `None` without a readable EDID.
    pub identity: Option<stilra_display::EdidIdentity>,
    /// Make, model and serial; empty without EDID.
    pub description: String,
    pub plane: u32,
    pub cursor: Option<u32>,
    pub mode: Mode,
    pub vrr: vrr::Plan,
    pub props: Vec<(u32, String, u32, u64)>,
}

pub(crate) fn valid_mode(mode: &Mode) -> bool {
    mode.hdisplay > 0 && mode.vdisplay > 0 && mode.clock > 0 && mode.htotal > 0 && mode.vtotal > 0
}

pub(crate) fn hz(mode: &Mode) -> f64 {
    if !valid_mode(mode) {
        return 0.0;
    }

    f64::from(mode.clock) * 1000.0 / f64::from(mode.htotal) / f64::from(mode.vtotal)
        * if mode.flags & 16 != 0 { 2.0 } else { 1.0 }
        / if mode.flags & 32 != 0 { 2.0 } else { 1.0 }
        / f64::from(mode.vscan.max(1))
}

/// `--mode` names a mode the monitor does not have.
#[derive(Debug)]
pub struct ModeUnavailable;

impl std::fmt::Display for ModeUnavailable {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("requested mode unavailable")
    }
}

impl std::error::Error for ModeUnavailable {}

fn select(
    modes: &[Mode],
    caps: Option<&stilra_display::Capabilities>,
    spec: Option<&str>,
) -> Result<Mode> {
    if let Some(spec) = spec {
        let (size, h) = spec.split_once('@').ok_or("expected WxH@Hz")?;
        let (w, y) = size.split_once('x').ok_or("expected WxH@Hz")?;
        let (w, y, h) = (w.parse::<u16>()?, y.parse::<u16>()?, h.parse::<f64>()?);
        if !h.is_finite() || h <= 0.0 {
            return Err("invalid refresh rate".into());
        }
        return modes
            .iter()
            .filter(|m| {
                valid_mode(m) && m.hdisplay == w && m.vdisplay == y && (hz(m) - h).abs() < 0.51
            })
            .min_by(|a, b| (hz(a) - h).abs().total_cmp(&(hz(b) - h).abs()))
            .copied()
            .ok_or_else(|| ModeUnavailable.into());
    }

    caps.and_then(|caps| displayid_preferred(modes, caps))
        .or_else(|| modes.iter().find(|m| valid_mode(m) && m.mode_type & 8 != 0))
        .or_else(|| modes.iter().find(|m| valid_mode(m)))
        .copied()
        .ok_or_else(|| "no modes".into())
}

fn displayid_preferred<'a>(
    modes: &'a [Mode],
    caps: &stilra_display::Capabilities,
) -> Option<&'a Mode> {
    let mut preferences = caps
        .modes
        .iter()
        .filter(|mode| {
            mode.preferred_by
                .contains(&stilra_display::Source::DisplayId)
        })
        .map(|mode| mode.timing)
        .peekable();
    preferences.peek()?;

    // Keep driver order within each size. The first timing within tolerance wins.
    let mut by_size = std::collections::HashMap::<_, Vec<_>>::new();
    for mode in modes.iter().filter(|mode| valid_mode(mode)) {
        let size = (u32::from(mode.hdisplay), u32::from(mode.vdisplay));
        by_size.entry(size).or_default().push((hz(mode), mode));
    }

    preferences.find_map(|timing| {
        let wanted = timing.refresh_hz();
        let candidates = by_size.get(&(timing.width, timing.height))?;
        candidates
            .iter()
            .find_map(|&(refresh, mode)| ((refresh - wanted).abs() < 0.1).then_some(mode))
    })
}

impl Plan {
    /// The hardware it holds, for the plans of other monitors; `overlays` are its planes.
    pub fn route(&self, overlays: Vec<u32>) -> crate::heads::routes::Route {
        crate::heads::routes::Route {
            connector: self.connector,
            crtc: self.crtc,
            pipe: self.pipe,
            primary: self.plane,
            cursor: self.cursor,
            overlays,
        }
    }

    /// The pointer is drawn into the picture instead.
    pub fn without_cursor(mut self) -> Self {
        let cursor = self.cursor.take();
        self.props.retain(|(object, ..)| Some(*object) != cursor);
        self
    }

    /// How its monitor is told apart.
    pub fn seen(&self) -> crate::heads::known::Seen {
        crate::heads::known::Seen {
            connector: self.name.clone(),
            edid: self.identity.clone(),
        }
    }

    /// `--dry-run --kms-snapshot DIR`: prints the plan of the saved connectors (layout) or
    /// of one saved connector, without a device.
    pub fn print_snapshot(dir: &std::path::Path, opts: &Options) -> Result<()> {
        let connectors = dir.join("connectors");

        if connectors.try_exists()? {
            return layout::print(&connectors, opts);
        }

        snapshot::print(dir, opts)
    }

    /// Frame pacing for this mode, before any flip.
    pub fn timing(&self) -> crate::timing::Timing {
        crate::timing::Timing::new(self.refresh_mhz())
            .blanking(self.mode.vdisplay, self.mode.vtotal)
    }

    pub fn refresh_mhz(&self) -> i32 {
        let mhz = (hz(&self.mode) * 1000.).round();
        if mhz.is_finite() && mhz >= 1.0 {
            mhz.min(f64::from(i32::MAX)) as i32
        } else {
            0
        }
    }
}

/// Plan time: the white the InfoFrame carries is the stored one.
pub fn plan_white(hdr: &mut hdr::HdrPlan, connector: &str) {
    let id = stilra_display::MonitorId::new(Some(&hdr.identity), connector);
    let state = crate::persist::load(&id).white.map(f64::from);

    hdr.known_white(state);
}

fn connector_name(connector: &Connector) -> String {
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
        types.get(connector.kind as usize).unwrap_or(&"Unknown"),
        connector.index
    )
}

fn print_dpms(active: Option<&stilra_sys_display::drm::Property>) {
    if let Some(active) = active {
        println!(
            "DPMS dry-run: ACTIVE id={} off=0 on=1 restore={}",
            active.id, active.value
        );
    }
}
