//! `hdr on|auto|off` on the running compositor and the mode column of its status.

use super::live::Live;
use crate::{
    backend::kms::{hdr_auto, hdr_switch},
    render::hdr_surface::content_on,
};

use wm_core::config::HdrMode;

fn switch_preserving_white(
    state: &mut crate::State,
    output: u32,
    switch: impl FnOnce(&mut crate::State) -> Result<(), String>,
) -> Result<(), String> {
    if !state.views.several() {
        let white = state.render.color_control.white();
        switch(state)?;
        if let Some(nits) = white
            && state.render.color_control.white() != white
        {
            state.set_reference_white(nits);
        }
        return Ok(());
    }
    state.in_view(output, |state| {
        if state.render.color_control.white().is_none() {
            return switch(state);
        }
        let mut result = Ok(());
        state.keeping_colors(true, |state| result = switch(state));
        result
    })
}

impl Live<'_, '_> {
    /// Sets the runtime HDR mode of the output named `name`.
    pub(super) fn apply_mode(&mut self, name: &str, mode: HdrMode) -> Result<(), String> {
        self.refuse_blind()?;

        if let Some(mut parts) = self.kms.take() {
            let output = self.state.outputs.iter().find(|output| output.name == name);
            let output = output.map(|output| (output.id, content_on(self.state, output.canvas)));
            let result = output
                .ok_or_else(|| "display not active".to_owned())
                .and_then(|(output, content)| {
                    switch_preserving_white(self.state, output, |state| {
                        hdr_switch::set_mode(
                            &mut parts,
                            output,
                            (self.options, state),
                            mode,
                            content,
                        )
                    })
                });
            self.kms = Some(parts);
            result?;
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

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn targeted_mode_preserves_distinct_whites() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let state = &mut scene.state;
    state.add_outputs(1);
    let ids = [state.outputs[0].id, state.outputs[1].id];
    state.set_reference_white(180);
    state.split_views(&ids);
    state.in_view(ids[0], |state| {
        state.keeping_colors(true, |state| state.set_reference_white(240))
    });
    assert_eq!(
        state.in_view(ids[1], |state| state.render.color_control.white()),
        Some(240)
    );
    for id in [ids[1], ids[1], ids[0]] {
        switch_preserving_white(state, id, |_| Ok(())).unwrap();
        assert_eq!(
            state.in_view(ids[0], |state| state.render.color_control.white()),
            Some(180)
        );
        assert_eq!(
            state.in_view(ids[1], |state| state.render.color_control.white()),
            Some(240)
        );
    }
}
