//! The running compositor as a control target.

use wm_color_ops::output_color::{Settings, gamut_text};
use wm_ctl::hdr::{OutputStatus, Target};
use wm_kms_api::report;
use wm_render::views::ViewsState as _;

use crate::{backend::kms::session::Parts, state::State};

use wm_core::config::HdrMode;

use std::path::{Path, PathBuf};

pub struct Live<'a, 'k> {
    pub state: &'a mut State,
    pub options: &'a mut wm_kms::plan::Options,
    /// Present on the KMS backend.
    pub kms: Option<Parts<'a, 'k>>,
    pub config: Option<&'a Path>,
}

impl<'a, 'k> Live<'a, 'k> {
    pub fn new(
        state: &'a mut State,
        options: &'a mut wm_kms::plan::Options,
        kms: Option<Parts<'a, 'k>>,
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
    /// Why the monitor of `output` cannot show HDR, if it cannot.
    fn incapable(&mut self, output: u32) -> Option<String> {
        if let Some(parts) = &self.kms {
            let probed =
                wm_backend_display::hdr_switch::probe(parts, output, self.options, self.state);
            return probed.err().map(|error| error.to_string());
        }

        if self.options.backend == "kms" {
            return Some("KMS display control unavailable".to_owned());
        }

        (self.state.hdr.per_output.is_none())
            .then(|| "this backend has no runtime HDR switch".to_owned())
    }

    fn runs_hdr(&self, output: &wm_output::outputs::Output) -> bool {
        if let Some(parts) = &self.kms {
            wm_backend_display::hdr_switch::active(parts.session.as_ref(), output.id)
        } else if self.state.hdr.per_output.is_none() {
            self.state.render.output_color.is_some()
        } else {
            output.hdr
        }
    }

    pub(super) fn settings(&self) -> Option<Settings> {
        settings(self.state)
    }

    pub(super) fn refuse_blind(&self) -> Result<(), String> {
        if self.options.backend == "kms" && self.kms.is_none() {
            return Err("KMS display control unavailable; nothing changed".into());
        }

        Ok(())
    }
}

/// What the colour stage of one monitor does now.
struct Shown {
    white: u16,
    white_source: &'static str,
    peak: Option<f32>,
    gamut: Option<String>,
    frame_average: Option<f64>,
}

impl Live<'_, '_> {
    fn output_status(&mut self, index: usize) -> OutputStatus {
        let id = self.state.outputs[index].id;
        let incapable = self.incapable(id);
        let shown = self.state.in_view(id, |state| shown(state));
        let output = &self.state.outputs[index];
        let hdr = self.runs_hdr(output);
        let (mode, reason) = self.mode_status(&output.name, hdr, incapable.is_some());
        let overridden = if self.kms.is_some() {
            self.options.runtime_hdr.contains_key(&output.name)
        } else {
            self.state
                .hdr
                .overrides
                .iter()
                .any(|(name, _)| *name == output.name)
        };

        OutputStatus {
            name: output.name.clone(),
            hdr,
            mode,
            reason,
            incapable,
            white: shown.white,
            white_source: shown.white_source,
            peak: shown.peak,
            overridden,
            gamut: shown.gamut,
            frame_average: shown.frame_average,
        }
    }
}

fn settings(state: &State) -> Option<Settings> {
    let mut settings = state.render.color_control.base().cloned()?;

    if let Some(nits) = state.render.color_control.white() {
        settings.white = Some(nits);
    }

    Some(settings)
}

fn shown(state: &State) -> Shown {
    let settings = settings(state);
    let color = state.render.output_color.as_deref();
    let runtime = state.render.color_control.white();
    let (white, white_source) = match (color, &settings, runtime) {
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

    Shown {
        white,
        white_source,
        peak: color.map(|color| color.description.luminance.max),
        gamut: color.map(|color| gamut_text(&color.native)),
        frame_average: color
            .and_then(|color| color.frame_average)
            .or_else(|| settings.and_then(|settings| settings.frame_average)),
    }
}

impl Target for Live<'_, '_> {
    fn outputs(&mut self) -> Vec<OutputStatus> {
        (0..self.state.outputs.len())
            .map(|index| self.output_status(index))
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
            std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(dir.join("hdr-report.txt"), &text))
                .ok();
        }

        text
    }

    fn issue_facts(&mut self) -> String {
        format!(
            "{}\n{}",
            wm_profile_glue::issue::facts(self.state),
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
        self.state.hdr.overrides.retain(|(held, _)| held != name);
        self.options.runtime_hdr.remove(name);
    }

    fn config_path(&self) -> Option<PathBuf> {
        self.config.map(Path::to_path_buf)
    }
}
