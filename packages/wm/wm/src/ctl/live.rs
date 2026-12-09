//! The running compositor as a control target.

use super::hdr::{OutputStatus, Target};
use crate::{
    backend::kms::{Options, hdr_switch},
    render::output_color::Settings,
    state::State,
};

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

        (self.state.per_output_hdr.is_none())
            .then(|| "this backend has no runtime HDR switch".to_owned())
    }

    fn settings(&self) -> Option<Settings> {
        self.state.color_control.base().cloned()
    }
}

impl Target for Live<'_, '_> {
    fn outputs(&mut self) -> Vec<OutputStatus> {
        let incapable = self.incapable();
        let shared = self.state.per_output_hdr.is_none();
        let settings = self.settings();

        let (white, source) = match (&self.state.output_color, &settings) {
            (Some(color), _) => (
                color.description.luminance.reference_white as u16,
                color.white_source.as_str(),
            ),
            (None, Some(settings)) => {
                let (white, source) = settings.resolved_white();
                (white, source.as_str())
            }
            (None, None) => (0, "unknown"),
        };

        let peak = self
            .state
            .output_color
            .as_ref()
            .map(|color| color.description.luminance.max);
        let kms = self.kms_hdr();

        self.state
            .outputs
            .iter()
            .map(|output| OutputStatus {
                name: output.name.clone(),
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
            })
            .collect()
    }

    fn set_hdr(&mut self, name: &str, on: bool) -> Result<(), String> {
        if let Some(parts) = self.kms.take() {
            hdr_switch::switch(parts, self.options, self.state, on)?;
        } else {
            let settings = self.settings().ok_or("color settings not ready")?;
            self.state.hdr_override.retain(|(held, _)| held != name);
            self.state.hdr_override.push((name.to_owned(), on));
            self.state.reapply_hdr(&settings);
            return Ok(());
        }

        self.state.hdr_override.retain(|(held, _)| held != name);
        self.state.hdr_override.push((name.to_owned(), on));

        Ok(())
    }

    fn clear_override(&mut self, name: &str) {
        self.state.hdr_override.retain(|(held, _)| held != name);
        self.options.runtime_hdr = None;
    }

    fn config_path(&self) -> Option<PathBuf> {
        self.config.map(Path::to_path_buf)
    }
}
