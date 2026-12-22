//! The running compositor as a control target.

use super::{
    hdr::{OutputStatus, Target},
    report,
};

use crate::{
    backend::kms::{Options, hdr_switch},
    render::output_color::{Settings, gamut_text},
    state::State,
};

use wm_core::config::HdrMode;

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

        (self.state.hdr.per_output.is_none())
            .then(|| "this backend has no runtime HDR switch".to_owned())
    }

    pub(super) fn settings(&self) -> Option<Settings> {
        let mut settings = self.state.render.color_control.base().cloned()?;

        if let Some(nits) = self.state.render.color_control.white() {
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
    pub(super) fn key(&self, name: &str) -> String {
        match (&self.kms, self.state.outputs.first()) {
            (Some(_), Some(first)) => first.name.clone(),
            _ => name.to_owned(),
        }
    }

    pub(super) fn refuse_blind(&self) -> Result<(), String> {
        if self.options.backend == "kms" && self.kms.is_none() {
            return Err("KMS display control unavailable; nothing changed".into());
        }

        Ok(())
    }
}

impl Target for Live<'_, '_> {
    fn outputs(&mut self) -> Vec<OutputStatus> {
        let incapable = self.incapable();
        let shared = self.state.hdr.per_output.is_none();
        let settings = self.settings();
        let runtime = self.state.render.color_control.white();

        let (white, source) = match (&self.state.render.output_color, &settings, runtime) {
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
            .render
            .output_color
            .as_ref()
            .map(|color| color.description.luminance.max);
        let kms = self.kms_hdr();
        let color = self.state.render.output_color.as_deref();
        let gamut = color.map(|color| gamut_text(&color.native));
        let frame_average = color
            .and_then(|color| color.frame_average)
            .or_else(|| settings.as_ref().and_then(|s| s.frame_average));

        self.state
            .outputs
            .iter()
            .enumerate()
            .map(|(index, output)| {
                let name = if index == 0 {
                    self.connector(&output.name)
                } else {
                    output.name.clone()
                };

                let hdr = if self.kms.is_some() {
                    kms
                } else if shared {
                    self.state.render.output_color.is_some()
                } else {
                    output.hdr
                };

                let (mode, reason) = self.mode_status(&name, hdr, incapable.is_some());

                (name, hdr, mode, reason, output)
            })
            .map(|(name, hdr, mode, reason, output)| OutputStatus {
                name,
                hdr,
                mode,
                reason,
                incapable: incapable.clone(),
                white,
                white_source: source,
                peak,
                overridden: self
                    .state
                    .hdr
                    .overrides
                    .iter()
                    .any(|(n, _)| *n == output.name),
                gamut: gamut.clone(),
                frame_average,
            })
            .collect()
    }

    fn report(&mut self) -> String {
        let mut facts = self.facts();
        self.monitor_facts(&mut facts);

        if let Some(color) = self.state.render.output_color.as_deref() {
            let source = self
                .state
                .render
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

    fn issue_facts(&mut self) -> String {
        format!(
            "{}\n{}",
            crate::profile::issue::facts(self.state),
            self.report()
        )
    }

    fn issue_report(&mut self) -> Result<String, String> {
        let hdr = self.report();

        crate::profile::issue::write(self.state, Some(hdr))
            .map(|path| path.display().to_string())
            .map_err(|error| error.to_string())
    }

    fn set_mode(&mut self, name: &str, mode: HdrMode) -> Result<(), String> {
        self.apply_mode(name, mode)
    }

    fn clear_override(&mut self, name: &str) {
        let key = self.key(name);
        self.state.hdr.overrides.retain(|(held, _)| *held != key);
        self.options.runtime_hdr = None;
    }

    fn config_path(&self) -> Option<PathBuf> {
        self.config.map(Path::to_path_buf)
    }
}
