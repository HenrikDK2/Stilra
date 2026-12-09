//! The running compositor as a control target.

use super::{
    diagnostics::diagnostics,
    hdr::{OutputStatus, Target},
    report,
};

use crate::{
    backend::kms::{Options, Session, hdr_switch},
    render::output_color::{Settings, gamut_text},
    state::State,
};

use crate::backend::kms::plan::MetadataMode;
use std::path::{Path, PathBuf};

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

    pub(super) fn settings(&self) -> Option<Settings> {
        let mut settings = self.state.color_control.base().cloned()?;

        if let Some(nits) = self.state.color_control.white() {
            settings.white = Some(nits);
        }

        Some(settings)
    }

    /// The DRM connector (`DP-1`) on KMS; the compositor output name elsewhere.
    pub(super) fn connector(&self, fallback: &str) -> String {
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
        let session = self.kms.as_ref().and_then(|parts| parts.session.as_ref());
        let mut committed = session.map_or_else(Vec::new, Session::signalling);

        if let Some((mode, bytes)) = session.and_then(Session::committed_metadata) {
            committed.push(format!(
                "infoframe runtime={} bytes={}",
                mode.name(),
                report::hex(&bytes)
            ));
        } else if self.kms.is_none() && color.is_some() {
            // No connector to commit to: the mode is recorded, no bytes exist.
            committed.push(format!(
                "infoframe runtime={} bytes=- (no KMS output)",
                self.options.runtime_metadata.name()
            ));
        }

        let mut details = color.map_or_else(Vec::new, |color| diagnostics(color, committed));

        if color.is_some() {
            details.push(format!("cursor path={}", self.state.cursor.path));
        }

        if let Some(note) = settings.as_ref().and_then(|s| s.monitor.ddc_note.as_ref()) {
            details.push(format!("white chain {note}"));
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

    fn monitor_id(&mut self, name: &str) -> stilra_display::MonitorId {
        let facts = self.facts();
        let edid = (facts.output == name)
            .then(|| {
                facts
                    .edid
                    .as_deref()
                    .and_then(|bytes| stilra_display::parse(bytes).ok())
            })
            .flatten();

        stilra_display::MonitorId::new(
            edid.as_ref().map(stilra_display::EdidIdentity::of).as_ref(),
            name,
        )
    }

    fn report(&mut self) -> String {
        let mut facts = self.facts();
        self.monitor_facts(&mut facts);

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

            let runtime = match self.kms.as_ref() {
                Some(parts) => parts
                    .session
                    .as_ref()
                    .and_then(Session::committed_metadata)
                    .map(|(mode, _)| mode),
                None => Some(self.options.runtime_metadata),
            };

            if let Some(mode) = runtime.filter(|mode| *mode != MetadataMode::Content) {
                facts.metadata = Some(format!(
                    "{:?} (runtime: {})",
                    color.tuning.metadata,
                    mode.name()
                ));
            }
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

    fn set_metadata(&mut self, mode: MetadataMode) -> Result<String, String> {
        self.refuse_blind()?;
        let white = self
            .state
            .output_color
            .as_ref()
            .map(|color| color.description.luminance.reference_white as u16)
            .ok_or("output is not in HDR")?;
        let Some(session) = self.kms.as_mut().and_then(|parts| parts.session.as_mut()) else {
            self.options.runtime_metadata = mode;

            return Ok(format!(
                "infoframe: {} recorded; no KMS output, nothing committed",
                mode.name()
            ));
        };

        session.recommit_metadata(mode, white)?;

        Ok(format!(
            "infoframe: {} committed at white {white} nits (no modeset)",
            mode.name()
        ))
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
