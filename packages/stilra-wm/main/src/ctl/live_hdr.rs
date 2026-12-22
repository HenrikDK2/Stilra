//! `hdr on|auto|off` on the running compositor and the mode column of its status.

use super::live::Live;
use crate::{
    backend::kms::{hdr_auto, hdr_switch},
    render::hdr_surface::content_on,
};

use wm_core::config::HdrMode;

impl Live<'_, '_> {
    /// Sets the runtime HDR mode of the output named `name`.
    pub(super) fn apply_mode(&mut self, name: &str, mode: HdrMode) -> Result<(), String> {
        self.refuse_blind()?;
        let white = self.state.render.color_control.white();

        if let Some(mut parts) = self.kms.take() {
            let output = self.state.outputs.iter().find(|output| output.name == name);
            let output = output.map(|output| (output.id, content_on(self.state, output.canvas)));
            let result = output
                .ok_or_else(|| "display not active".to_owned())
                .and_then(|(output, content)| {
                    let control = (&mut *self.options, &mut *self.state);
                    hdr_switch::set_mode(&mut parts, output, control, mode, content)
                });
            self.kms = Some(parts);
            result?;

            if let Some(nits) = white {
                self.state.set_reference_white(nits);
            }
        } else {
            let settings = self.settings().ok_or("color settings not ready")?;
            self.state.hdr.overrides.retain(|(held, _)| held != name);
            self.state.hdr.overrides.push((name.to_owned(), mode));

            if mode == HdrMode::Auto {
                hdr_auto::step(None, self.options, self.state, hdr_auto::now());
            }

            self.state.reapply_hdr(&settings);
            return Ok(());
        }

        self.state.hdr.overrides.retain(|(held, _)| held != name);
        self.state.hdr.overrides.push((name.to_owned(), mode));

        Ok(())
    }

    /// The `hdr` mode of output `name` and, under `auto`, why it signals `hdr`.
    pub(super) fn mode_status(
        &self,
        name: &str,
        hdr: bool,
        incapable: bool,
    ) -> (Option<HdrMode>, Option<String>) {
        let mode = if self.kms.is_some() {
            self.options.hdr_mode(name)
        } else {
            self.state.hdr_mode(name)
        };
        let reason = (mode == Some(HdrMode::Auto)).then(|| {
            let held = self.state.hdr.auto.iter().find(|(held, _)| held == name);

            match (held, hdr) {
                (_, false) if incapable => "display not HDR-capable".to_owned(),
                (Some((_, auto)), _) => auto.reason(hdr, hdr_auto::now()).to_owned(),
                (None, true) => "hdr content visible".to_owned(),
                (None, false) => "no hdr content".to_owned(),
            }
        });

        (mode, reason)
    }
}
