//! `hdr on|auto|off` on the running compositor and the mode column of its status.

use super::live::Live;
use wm_color_ops::color_control::keeping_colors;
use wm_hdr::visibility::content_on;
use wm_render::views::ViewsState as _;

use wm_core::config::HdrMode;

fn switch_preserving_white(
    state: &mut crate::State,
    output: u32,
    switch: impl FnOnce(&mut crate::State) -> Result<(), String>,
) -> Result<(), String> {
    state.in_view(output, |state| {
        switch(state)?;
        let (Some(white), Some(color)) = (
            state.render.color_control.white(),
            state.render.output_color.as_ref(),
        ) else {
            return Ok(());
        };

        // Starting an HDR target rebuilds its description but keeps the runtime override.
        // Match hdr_white::effective_white, including the configured brightness.
        let expected = (u32::from(white) * u32::from(color.tuning.brightness) / 100).max(1);
        if color.description.luminance.reference_white as u32 != expected {
            // Reapply this view's overrides without changing the others.
            keeping_colors(state, true, |_| {});
        }
        Ok(())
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
                        wm_profile_report::frames::gauges::request(
                            wm_profile_report::frames::gauges::MODE_CHANGE,
                        );
                        wm_backend_display::hdr_switch::set_mode(
                            &mut parts,
                            output,
                            (self.options, state),
                            mode,
                            content,
                        )
                        .map_err(|error| error.to_string())
                    })
                });
            self.kms = Some(parts);
            result?;
        } else {
            let settings = self.settings().ok_or("color settings not ready")?;
            self.state.hdr.overrides.retain(|(held, _)| held != name);
            self.state.hdr.overrides.push((name.to_owned(), mode));

            if mode == HdrMode::Auto {
                wm_backend_display::hdr_auto::step(
                    None::<crate::backend::kms::session::Parts<'_, '_>>,
                    self.options,
                    self.state,
                    wm_backend_display::hdr_auto::now(),
                );
            }

            wm_color_ops::hdr_switch::reapply_hdr(self.state, &settings);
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
                (Some((_, auto)), _) => auto
                    .reason(hdr, wm_backend_display::hdr_auto::now())
                    .to_owned(),
                (None, true) => "hdr content visible".to_owned(),
                (None, false) => "no hdr content".to_owned(),
            }
        });

        (mode, reason)
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::switch_preserving_white;
    use crate::State;
    use wm_color_ops::color_control::{keeping_colors, set_reference_white};
    use wm_color_ops::output_color::{Settings, start_with_target};
    use wm_core::pixels::Pixels;
    use wm_render::views::ViewsState as _;
    use wm_testbed::Scene;
    use wm_window::outputs::add_outputs;

    fn start_hdr(state: &mut State, configured: u16, brightness: u8) {
        let settings = Settings {
            white: Some(configured),
            frame_average: None,
            peak: None,
            min: None,
            edid_primaries: None,
            tuning: wm_core::config::ColorTuning {
                brightness,
                ..Default::default()
            },
            monitor: Default::default(),
        };
        start_with_target(state, settings, Pixels::Pending);
    }

    fn assert_white(state: &mut State, output: u32, runtime: u16, displayed: u16) {
        state.in_view(output, |state| {
            assert_eq!(state.render.color_control.white(), Some(runtime));
            let color = state.render.output_color.as_ref().expect("test fixture");
            assert_eq!(
                color.description.luminance.reference_white as u16,
                displayed
            );
        });
    }

    #[stilra_unit::test]
    fn single_monitor_restores_runtime_white_after_starting_hdr() {
        let mut scene = Scene::new(1);
        let state = &mut scene.state;
        let output = state.outputs[0].id;
        set_reference_white(state, 180);
        switch_preserving_white(state, output, |state| {
            start_hdr(state, 300, 100);
            assert_white(state, output, 180, 300);
            Ok(())
        })
        .expect("test fixture");
        assert_white(state, output, 180, 180);
    }

    #[stilra_unit::test]
    fn target_white_includes_the_configured_brightness() {
        let mut scene = Scene::new(1);
        let state = &mut scene.state;
        let output = state.outputs[0].id;
        set_reference_white(state, 180);
        switch_preserving_white(state, output, |state| {
            start_hdr(state, 240, 75);
            assert_white(state, output, 180, 180);
            Ok(())
        })
        .expect("test fixture");
        assert_white(state, output, 180, 135);
    }

    fn two_monitors(state: &mut State) -> [u32; 2] {
        add_outputs(state, 1);
        let ids = [state.outputs[0].id, state.outputs[1].id];
        state.split_views(&ids);
        state.every_view(|state| start_hdr(state, 300, 100));
        set_reference_white(state, 180);
        // Keep the home monitor at 180 while applying the second monitor's white.
        state.in_view(ids[0], |state| {
            keeping_colors(state, true, |state| set_reference_white(state, 240));
        });
        assert_white(state, ids[0], 180, 180);
        assert_white(state, ids[1], 240, 240);
        ids
    }

    #[stilra_unit::test]
    fn targeted_mode_preserves_distinct_whites() {
        let mut scene = Scene::new(1);
        let state = &mut scene.state;
        let [home, other] = two_monitors(state);
        for (id, runtime, peer) in [(other, 240, home), (home, 180, other)] {
            mark_tuning(state, peer);
            switch_preserving_white(state, id, |state| {
                start_hdr(state, 320, 100);
                assert_white(state, id, runtime, 320);
                Ok(())
            })
            .expect("test fixture");
            assert_white(state, home, 180, 180);
            assert_white(state, other, 240, 240);
            assert_untouched(state, peer);
        }
    }

    // Retuning from the stored base would reset this active tuning to zero.
    fn mark_tuning(state: &mut State, id: u32) {
        state.in_view(id, |state| {
            state
                .render
                .output_color
                .as_mut()
                .expect("test fixture")
                .tuning
                .vividness = 17;
        });
    }

    fn assert_untouched(state: &mut State, id: u32) {
        state.in_view(id, |state| {
            assert_eq!(
                state
                    .render
                    .output_color
                    .as_ref()
                    .expect("test fixture")
                    .tuning
                    .vividness,
                17
            );
        });
    }

    #[stilra_unit::test]
    fn unchanged_signalling_never_retunes_the_target() {
        let mut scene = Scene::new(1);
        let state = &mut scene.state;
        let [home, other] = two_monitors(state);
        for (brightness, shown) in [(100, 240), (75, 180)] {
            state.in_view(other, |state| start_hdr(state, 240, brightness));
            mark_tuning(state, other);
            for _ in 0..2 {
                switch_preserving_white(state, other, |state| {
                    assert_white(state, other, 240, shown);
                    Ok(())
                })
                .expect("test fixture");
                assert_untouched(state, other);
                assert_white(state, home, 180, 180);
                assert_white(state, other, 240, shown);
            }
        }
    }

    #[stilra_unit::test]
    fn refused_switch_does_not_repair_or_retune_the_target() {
        let mut scene = Scene::new(1);
        let state = &mut scene.state;
        let [home, other] = two_monitors(state);
        state.in_view(other, |state| start_hdr(state, 320, 100));
        mark_tuning(state, other);
        let result = switch_preserving_white(state, other, |_| Err("refused".into()));
        assert_eq!(result, Err("refused".into()));
        assert_untouched(state, other);
        assert_white(state, other, 240, 320);
        assert_white(state, home, 180, 180);
    }
}
