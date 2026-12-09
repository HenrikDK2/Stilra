//! The running compositor as a control target.

use super::{
    hdr::{OutputStatus, Target},
    report::{self, Facts},
};

use crate::{
    backend::kms::{Options, Session, hdr_switch},
    render::output_color::{OutputColor, Settings, gamut_text},
    state::State,
};

use std::path::{Path, PathBuf};
use wm_core::config::HdrMetadata;

pub(crate) struct Live<'a, 'k> {
    pub state: &'a mut State,
    pub options: &'a mut Options,
    /// Present on the KMS backend.
    pub kms: Option<hdr_switch::Parts<'a, 'k>>,
    pub config: Option<&'a Path>,
}

impl<'a, 'k> Live<'a, 'k> {
    pub(crate) fn new(
        state: &'a mut State,
        options: &'a mut Options,
        kms: Option<hdr_switch::Parts<'a, 'k>>,
        config: Option<&'a Path>,
    ) -> Self {
        Self {
            state,
            options,
            kms,
            config,
        }
    }
}

impl Live<'_, '_> {
    fn kms_hdr(&self) -> bool {
        self.kms
            .as_ref()
            .is_some_and(|parts| hdr_switch::active(parts.session.as_ref()))
    }

    fn incapable(&mut self) -> Option<String> {
        if let Some(parts) = &self.kms {
            return hdr_switch::probe(parts.devices, parts.session.as_ref(), self.options).err();
        }

        if self.options.backend == "kms" {
            return Some("KMS display control unavailable".to_owned());
        }

        (self.state.per_output_hdr.is_none())
            .then(|| "this backend has no runtime HDR switch".to_owned())
    }

    fn settings(&self) -> Option<Settings> {
        let mut settings = self.state.color_control.base().cloned()?;

        if let Some(nits) = self.state.color_control.white() {
            settings.white = Some(nits);
        }

        Some(settings)
    }

    /// The DRM connector (`DP-1`) on KMS; the compositor output name elsewhere.
    fn connector(&self, fallback: &str) -> String {
        self.kms
            .as_ref()
            .and_then(|parts| hdr_switch::connector(parts.session.as_ref()))
            .unwrap_or_else(|| fallback.to_owned())
    }

    /// Key of the runtime override: KMS drives output 1 whatever the connector is called.
    fn key(&self, name: &str) -> String {
        match (&self.kms, self.state.outputs.first()) {
            (Some(_), Some(first)) => first.name.clone(),
            _ => name.to_owned(),
        }
    }

    fn refuse_blind(&self) -> Result<(), String> {
        if self.options.backend == "kms" && self.kms.is_none() {
            return Err("KMS display control unavailable; nothing changed".into());
        }

        Ok(())
    }
}

/// `status --verbose` facts of a running HDR output, one per line.
fn diagnostics(color: &OutputColor, committed: Vec<String>) -> Vec<String> {
    let xy = |[x, y]: [f64; 2]| format!("({x:.4},{y:.4})");
    let luminance = &color.description.luminance;

    let (cll, fall) = match color.tuning.metadata {
        HdrMetadata::Content => (
            format!("{}", luminance.max.round()),
            format!("{}", luminance.reference_white.round()),
        ),
        HdrMetadata::None => ("0".into(), "0".into()),
    };

    let mut lines = vec![match &color.edid_primaries {
        Some([red, green, blue, white]) => format!(
            "edid primaries R{} G{} B{} W{}",
            xy(*red),
            xy(*green),
            xy(*blue),
            xy(*white)
        ),
        None => "edid primaries none".to_owned(),
    }];

    lines.push(format!("gamut {}", gamut_text(&color.native)));
    lines.push(format!(
        "frame-average raw {} nits",
        color
            .frame_average
            .map_or("-".to_owned(), |nits| format!("{nits:.1}"))
    ));
    lines.push(format!(
        "peak {} nits min {} nits",
        luminance.max, luminance.min
    ));
    lines.push(format!(
        "metadata {:?} MaxCLL={cll} MaxFALL={fall}",
        color.tuning.metadata
    ));
    lines.push(format!("vividness {}%", color.tuning.vividness));

    lines.extend(committed);
    lines.push("cursor software (the plane bypasses PQ)".to_owned());

    lines
}

impl Target for Live<'_, '_> {
    fn outputs(&mut self) -> Vec<OutputStatus> {
        let incapable = self.incapable();
        let shared = self.state.per_output_hdr.is_none();
        let settings = self.settings();
        let runtime = self.state.color_control.white();

        let (white, source) = match (&self.state.output_color, &settings, runtime) {
            (Some(color), _, held) => (
                color.description.luminance.reference_white as u16,
                held.map_or(color.white_source.as_str(), |_| "runtime"),
            ),
            (None, _, Some(nits)) => (nits, "runtime"),
            (None, Some(settings), None) => {
                let (white, source) = settings.resolved_white();
                (white, source.as_str())
            }
            (None, None, None) => (0, "unknown"),
        };

        let peak = self
            .state
            .output_color
            .as_ref()
            .map(|color| color.description.luminance.max);
        let kms = self.kms_hdr();
        let color = self.state.output_color.as_deref();
        let gamut = color.map(|color| gamut_text(&color.native));
        let frame_average = color
            .and_then(|color| color.frame_average)
            .or_else(|| settings.as_ref().and_then(|s| s.frame_average));
        let committed = self
            .kms
            .as_ref()
            .and_then(|parts| parts.session.as_ref())
            .map_or_else(Vec::new, Session::signalling);
        let mut details = color.map_or_else(Vec::new, |color| diagnostics(color, committed));

        if color.is_some() {
            details.push(format!("cursor path={}", self.state.cursor.path));
        }

        self.state
            .outputs
            .iter()
            .enumerate()
            .map(|(index, output)| OutputStatus {
                name: if index == 0 {
                    self.connector(&output.name)
                } else {
                    output.name.clone()
                },
                hdr: if self.kms.is_some() {
                    kms
                } else if shared {
                    self.state.output_color.is_some()
                } else {
                    output.hdr
                },
                incapable: incapable.clone(),
                white,
                white_source: source,
                peak,
                overridden: self
                    .state
                    .hdr_override
                    .iter()
                    .any(|(n, _)| *n == output.name),
                gamut: gamut.clone(),
                frame_average,
                details: details.clone(),
            })
            .collect()
    }

    fn report(&mut self) -> String {
        let mut facts = Facts {
            output: self.connector(self.state.outputs.first().map_or("-", |o| o.name.as_str())),
            ..Facts::default()
        };

        if let Some(session) = self.kms.as_ref().and_then(|parts| parts.session.as_ref()) {
            session.report_facts(&mut facts);
        } else {
            facts.hdr = Some(self.state.output_color.is_some());
            let path = std::env::var_os("XDG_CONFIG_HOME")
                .map(|home| PathBuf::from(home).join("stilra/fixture.edid"));
            facts.edid = path.and_then(|path| std::fs::read(path).ok());
            facts.edid_source = if facts.edid.is_some() {
                "fixture.edid"
            } else {
                "none"
            };
        }

        if let Some(color) = self.state.output_color.as_deref() {
            let source = self
                .state
                .color_control
                .white()
                .map_or(color.white_source.as_str(), |_| "runtime");
            facts.white = Some((
                color.description.luminance.reference_white as u16,
                source.to_owned(),
            ));
            facts.gamut = Some(gamut_text(&color.native));
            facts.metadata = Some(format!("{:?}", color.tuning.metadata));
        }

        let text = report::render(&facts);

        // The crash reporter runs after the compositor is gone: keep the last report.
        if let Some(dir) = stilra_log::directory() {
            let _ = std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(dir.join("hdr-report.txt"), &text));
        }

        text
    }

    fn set_hdr(&mut self, name: &str, on: bool) -> Result<(), String> {
        self.refuse_blind()?;
        let key = self.key(name);
        let white = self.state.color_control.white();

        if let Some(mut parts) = self.kms.take() {
            let result = hdr_switch::switch(&mut parts, self.options, self.state, on);
            self.kms = Some(parts);
            result?;

            if let Some(nits) = white {
                self.state.set_reference_white(nits);
            }
        } else {
            let settings = self.settings().ok_or("color settings not ready")?;
            self.state.hdr_override.retain(|(held, _)| *held != key);
            self.state.hdr_override.push((key, on));
            self.state.reapply_hdr(&settings);
            return Ok(());
        }

        self.state.hdr_override.retain(|(held, _)| *held != key);
        self.state.hdr_override.push((key, on));

        Ok(())
    }

    fn set_white(&mut self, nits: u16) -> Result<String, String> {
        self.refuse_blind()?;
        self.state.set_reference_white(nits);

        let Some(session) = self.kms.as_mut().and_then(|parts| parts.session.as_mut()) else {
            return Ok("MaxFALL metadata: no KMS output".to_owned());
        };

        Ok(match session.recommit_max_fall(nits) {
            Ok(()) => format!("MaxFALL metadata: re-committed {nits} nits"),
            Err(reason) => format!("MaxFALL metadata: deferred to next modeset ({reason})"),
        })
    }

    fn set_gamut(&mut self, gamut: wm_core::config::SdrGamut) -> Result<(), String> {
        self.refuse_blind()?;
        self.state.set_sdr_gamut(gamut);

        Ok(())
    }

    fn clear_override(&mut self, name: &str) {
        let key = self.key(name);
        self.state.hdr_override.retain(|(held, _)| *held != key);
        self.options.runtime_hdr = None;
    }

    fn config_path(&self) -> Option<PathBuf> {
        self.config.map(Path::to_path_buf)
    }
}
