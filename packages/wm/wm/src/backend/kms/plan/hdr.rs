mod auto;
mod select;

pub use auto::{Auto, Engaged};
pub use select::{HdrPlan, MetadataMode};

use stilra_display::{Capabilities, Overrides};
use stilra_sys::drm::{self, Properties};

/// Values used by the initial atomic request and by its restore request.
pub struct Setting {
    pub key: &'static str,
    pub id: u32,
    pub value: u64,
    pub previous: u64,
    pub sdr: u64,
}

/// Whether a connector should enter HDR signalling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// `hdr = no` or `--hdr off`.
    Off,
    /// No setting: HDR when the display reports PQ, else SDR without complaint.
    Auto,
    /// `hdr = yes` or `--hdr on`: a refusal is a warning.
    On,
    /// `hdr = auto`: HDR as `Auto` selects it while `engaged` (HDR content is
    /// visible), SDR otherwise; a refusal is no warning.
    Content { engaged: bool },
}

impl Request {
    /// Whether the request asks for HDR signalling.
    fn wants_hdr(self) -> bool {
        !matches!(self, Self::Off | Self::Content { engaged: false })
    }
}

impl From<bool> for Request {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub struct ConnectorPlan {
    request: Request,
    pub hdr: Option<HdrPlan>,
    pub sdr_format: u32,
    pub settings: Vec<Setting>,
    fallback: Option<String>,
    /// The driver refused the HDR modeset after the plan chose HDR.
    rejected: bool,
    /// What `hdr = yes` overrode in the EDID.
    warnings: Vec<String>,
}

impl ConnectorPlan {
    pub fn new(
        request: Request,
        caps: Option<&mut Capabilities>,
        props: &Properties,
        formats: &[u32],
        overrides: &Overrides,
        brightness: u8,
    ) -> Self {
        let force = request == Request::On;
        let (hdr, fallback, warnings) = match request
            .wants_hdr()
            .then(|| HdrPlan::select(caps, props, formats, overrides, brightness, force))
        {
            Some(Ok((plan, warnings))) => (Some(plan), None, warnings),
            Some(Err(reason)) => (None, Some(reason), Vec::new()),
            None => (None, None, Vec::new()),
        };
        let sdr_bpc = props
            .get(drm::MAX_BPC)
            .map_or(8, |p| match p.values.as_slice() {
                [lo, hi] if lo <= hi => 8u64.clamp(*lo, *hi),
                _ => p.value,
            });
        let settings = [
            (drm::HDR_OUTPUT_METADATA, 0),
            (drm::COLORSPACE, hdr.as_ref().map_or(0, |h| h.colorspace)),
            (drm::MAX_BPC, hdr.as_ref().map_or(sdr_bpc, |h| h.bpc)),
        ]
        .into_iter()
        .filter_map(|(key, value)| {
            props.get(key).map(|p| Setting {
                key,
                id: p.id,
                value,
                previous: p.value,
                sdr: if key == drm::MAX_BPC { sdr_bpc } else { 0 },
            })
        })
        .collect();
        Self {
            request,
            sdr_format: if hdr.is_some() && !formats.contains(&super::FORMAT) {
                drm::XR30
            } else {
                super::FORMAT
            },
            hdr,
            settings,
            fallback,
            rejected: false,
            warnings,
        }
    }

    /// Takes the restore values of `old`, the plan of the same connector before
    /// this compositor changed it; a re-plan reads the connector as we left it.
    pub fn inherit_previous(&mut self, old: &Self) {
        for setting in &mut self.settings {
            if let Some(held) = old.settings.iter().find(|held| held.key == setting.key) {
                setting.previous = held.previous;
            }
        }
    }

    /// Restore writes of the non-blob settings: property id and value.
    #[cfg(test)]
    pub fn restore_values(&self) -> Vec<(u32, u64)> {
        self.settings.iter().map(|p| (p.id, p.previous)).collect()
    }

    /// The driver refused the HDR modeset: the connector is SDR with `reason`.
    pub fn fall_back(&mut self, reason: String) {
        self.hdr = None;
        self.fallback = Some(reason);
        self.rejected = true;

        for setting in &mut self.settings {
            setting.value = setting.sdr;
        }
    }

    /// What `hdr = yes` forced past the EDID.
    #[cfg(test)]
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Whether `other` signals the connector identically.
    pub fn same_signalling(&self, other: &Self) -> bool {
        match (&self.hdr, &other.hdr) {
            (None, None) => true,
            (Some(a), Some(b)) => a.same_as(b),
            _ => false,
        }
    }

    /// What the connector was last committed with, or why it is SDR. `value`
    /// reads a committed connector property by name.
    pub fn signalling(&self, value: impl Fn(&str) -> String) -> Vec<String> {
        let Some(hdr) = self.hdr.as_ref() else {
            return self
                .fallback
                .iter()
                .map(|reason| {
                    if self.rejected {
                        format!("SDR (HDR modeset rejected): {reason}")
                    } else {
                        format!("SDR: {reason}")
                    }
                })
                .collect();
        };

        let word = |at: usize| u16::from_ne_bytes([hdr.metadata[at], hdr.metadata[at + 1]]);
        let format = String::from_utf8_lossy(&hdr.format.to_le_bytes()).into_owned();

        vec![
            format!(
                "committed Colorspace={} (BT2020_RGB id {}) max bpc={}",
                value("Colorspace"),
                hdr.colorspace(),
                value("max bpc")
            ),
            format!(
                "committed InfoFrame max-mastering={} min-mastering={} MaxCLL={} MaxFALL={}",
                word(22),
                word(24),
                word(26),
                word(28)
            ),
            format!("committed framebuffer format {format}"),
        ]
    }

    /// Why the connector stayed SDR despite being asked for HDR.
    pub fn fallback_reason(&self) -> Option<&str> {
        self.fallback.as_deref()
    }

    /// Logs the connector's HDR decision and the exact property values the
    /// first atomic commit carries, so a log shows why a display stayed SDR.
    pub fn log(&self, output: &str) {
        let message = self.describe();

        for warning in &self.warnings {
            stilra_log::warn!("kms", output = output, "{warning}");
        }

        if self.hdr.is_none() && self.request == Request::On && self.fallback.is_some() {
            stilra_log::warn!("kms", output = output, "{message}");
        } else {
            stilra_log::info!("kms", output = output, "{message}");
        }
    }

    /// Property changes of the first atomic commit, or of the SDR retry.
    pub fn values(&self, retry: bool) -> String {
        self.settings
            .iter()
            .map(|p| match &self.hdr {
                Some(h) if p.key == drm::HDR_OUTPUT_METADATA && !retry => {
                    format!("{}=blob({})", p.key, hex(&h.metadata))
                }
                _ if retry => format!("{}: {} -> {}", p.key, p.value, p.sdr),
                _ => format!("{}: {} -> {}", p.key, p.previous, p.value),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The HDR decision with the committed values or the reason for SDR.
    pub fn describe(&self) -> String {
        match (&self.hdr, &self.fallback, self.request) {
            (Some(h), ..) => format!(
                "HDR on: format={} peak_nits={:?} min_nits={:?} reference_white={} ({}) {}",
                String::from_utf8_lossy(&h.format.to_le_bytes()),
                h.peak,
                h.min,
                h.white,
                h.white_source.as_str(),
                self.values(false)
            ),
            (None, Some(reason), Request::On) => {
                format!("HDR requested but SDR fallback: {reason}")
            }
            (None, Some(reason), _) => format!("HDR not used (auto): {reason}"),
            (None, None, Request::Content { .. }) => {
                format!("HDR off (auto, no HDR content): {}", self.values(false))
            }
            (None, None, _) => format!("HDR off: {}", self.values(false)),
        }
    }

    pub fn print(&self) {
        let format = self.hdr.as_ref().map_or(super::FORMAT, |h| h.format);
        println!("format={}", String::from_utf8_lossy(&format.to_le_bytes()));

        if let Some(reason) = &self.fallback {
            println!("SDR fallback: {reason}");
        }

        for p in &self.settings {
            if p.key == drm::HDR_OUTPUT_METADATA
                && let Some(h) = &self.hdr
            {
                print!("{} id={} blob=", p.key, p.id);

                for byte in h.metadata {
                    print!("{byte:02x}");
                }

                println!();
            } else {
                println!("{} id={} value={}", p.key, p.id, p.value);
            }
        }
    }

    pub fn print_restore(&self) {
        if self.hdr.is_some() {
            println!(
                "on HDR rejection: format={}",
                String::from_utf8_lossy(&self.sdr_format.to_le_bytes())
            );

            for p in &self.settings {
                println!("retry: {} id={} value={}", p.key, p.id, p.sdr);
            }
        }

        for p in &self.settings {
            println!("restore: {} id={} value={}", p.key, p.id, p.previous);
        }
    }
}
