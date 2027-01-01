//! What the user wants of each monitor: the `output` blocks of the config, and changes
//! made with `stilra output` that hold until those blocks change.

use super::outputs::{self, Output};
use crate::output::relayout::OutputRelayoutState;
use crate::{prelude::*, state::State};
use wm_core::config::{Config, NamedOutput, WorkspaceMode, XwaylandScale};
use wm_core::focus::{WorkspaceRules, WorkspaceSet};

/// Kept for monitors that connect later.
#[derive(Default)]
pub(crate) struct MonitorSettings {
    /// Blocks of the config, changed as the user asked at runtime.
    named: Vec<NamedOutput>,
    /// The same blocks as they stand in the config.
    configured: Vec<NamedOutput>,
    workspaces: WorkspaceMode,
    /// `output { scale }` in 120ths.
    scale_120: Option<u32>,
    xwayland: XwaylandScale,
}

impl MonitorSettings {
    /// Takes the settings of `config`; returns whether they changed. New blocks end what
    /// was set at runtime.
    pub(super) fn configure(&mut self, config: &Config) -> bool {
        self.scale_120 = config.scale_120;
        self.xwayland = config.xwayland_scale;
        let blocks_changed = self.configured != config.named_outputs;
        let changed = blocks_changed || self.workspaces != config.workspaces;
        self.workspaces = config.workspaces;

        if blocks_changed {
            self.named.clone_from(&config.named_outputs);
            self.configured.clone_from(&config.named_outputs);
        }

        changed
    }

    /// Puts `change` over the settings of `output`. Only one monitor is the primary one.
    fn change(&mut self, output: &Output, change: NamedOutput) {
        if change.primary {
            for named in &mut self.named {
                named.primary = false;
            }
        }

        let block = self.block_of(output);
        let mut settings = match self.named.iter().find(|named| named.name == block) {
            Some(settings) => change.or(settings),
            None => change,
        };
        settings.name = block.to_owned();
        self.named.retain(|named| named.name != settings.name);
        self.named.push(settings);
    }

    pub(crate) fn of(&self, output: &Output) -> Option<NamedOutput> {
        output.settings(&self.named)
    }

    /// The blocks in force, changes made at runtime included.
    pub(crate) fn named(&self) -> &[NamedOutput] {
        &self.named
    }

    /// Name of the config block that decides about `output`.
    pub(crate) fn block_of<'a>(&self, output: &'a Output) -> &'a str {
        let by_monitor = |named: &NamedOutput| named.name == output.description;

        if self.configured.iter().any(by_monitor) {
            &output.description
        } else {
            &output.name
        }
    }

    /// Names of the config blocks with `primary = yes`.
    pub(crate) fn primary_blocks(&self) -> Vec<String> {
        self.configured
            .iter()
            .filter(|named| named.primary)
            .map(|named| named.name.clone())
            .collect()
    }

    /// Index of the primary output among the connected ones.
    pub(crate) fn primary(&self, outputs: &[Output]) -> usize {
        outputs::primary(outputs, &self.named)
    }

    /// How the connected `outputs` divide the workspaces.
    pub(super) fn rules(&self, outputs: &[Output]) -> WorkspaceRules {
        let primary = outputs.get(self.primary(outputs));
        let mut listed = WorkspaceSet::default();

        for workspace in self.named.iter().flat_map(|named| named.workspaces.iter()) {
            listed.insert(workspace);
        }

        WorkspaceRules {
            mode: self.workspaces,
            primary: primary.map_or(0, |output| output.id),
            primary_chosen: primary
                .and_then(|output| self.of(output))
                .is_some_and(|settings| settings.primary),
            listed,
        }
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn live_position_does_not_save_the_connectors_scale_into_the_monitor_block() {
    let config = Config::parse(
        "output DP-1 {\n scale = 1.25\n}\noutput DP-2 {\n scale = 2\n}\n\
         output \"ACM Wide 2\" {\n position = 0,0\n}\n",
        wm_core::keymap::Mods::SUPER,
    )
    .unwrap();
    let mut settings = MonitorSettings::default();
    settings.configure(&config);

    let mut output = Output::new(2, 1280, 720);
    output.name = "DP-1".into();
    output.description = "ACM Wide 2".into();
    assert_eq!(settings.of(&output).unwrap().scale_120, Some(150));

    let mut change = NamedOutput::new("");
    change.position = Some((500, 300));
    settings.change(&output, change);
    output.name = "DP-2".into();
    let moved = settings.of(&output).unwrap();
    assert_eq!(moved.scale_120, Some(240));
    assert_eq!(moved.position, Some((500, 300)));
}

/// Output settings behaviour of the compositor.
pub(crate) trait OutputSettingsState: Sized {
    /// Applies the `output` blocks of a reloaded config.
    fn reload_outputs(&mut self, config: &Config);
    /// Changes the output `id` until the `output` blocks of the config change.
    fn change_output(&mut self, id: u32, change: NamedOutput);
    /// Gives headless outputs the size and refresh rate they are set to.
    fn set_headless_modes(&mut self) -> bool;
    /// Runs `update`, which tells whether it changed an output, with the settings of every
    /// monitor applied to the outputs that stay, go and come. Returns whether any did.
    fn follow_monitor_settings(&mut self, update: impl FnOnce(&mut Self) -> bool) -> bool;
    fn apply_monitor_settings(&mut self, changed: bool);
}

impl OutputSettingsState for State {
    fn reload_outputs(&mut self, config: &Config) {
        let changed = self.displays.monitors.configure(config);
        self.apply_monitor_settings(changed);
    }

    fn change_output(&mut self, id: u32, change: NamedOutput) {
        let away = &self.displays.unplugged;

        if let Some(output) = self.outputs.iter().chain(away).find(|o| o.id == id) {
            self.displays.monitors.change(output, change);
            self.apply_monitor_settings(true);
            self.arrange();
        }
    }

    fn set_headless_modes(&mut self) -> bool {
        let mut changed = false;

        for output in self.outputs.iter_mut().chain(&mut self.displays.unplugged) {
            let Some(mode) = self.displays.monitors.of(output).and_then(|o| o.mode) else {
                continue;
            };
            let size = (mode.width, mode.height);
            let refresh_mhz = mode.refresh_mhz.unwrap_or(output.refresh_mhz);

            if (output.native_size(), output.refresh_mhz) != (size, refresh_mhz) {
                output.set_native_size(size);
                output.refresh_mhz = refresh_mhz;
                changed = true;
            }
        }

        changed
    }

    fn follow_monitor_settings(&mut self, update: impl FnOnce(&mut Self) -> bool) -> bool {
        let settings = &self.displays.monitors;
        let (scale, xwayland) = (settings.scale_120, settings.xwayland);
        let named = settings.named.clone();
        self.set_output_scales(scale, &named, xwayland, false);

        self.change_outputs(|state| {
            let updated = update(state);
            state.switch_outputs(&named) || updated
        })
    }

    fn apply_monitor_settings(&mut self, changed: bool) {
        // KMS plans its own modes.
        let resized = self.follow_monitor_settings(|state| {
            !state.clock.presentation && state.set_headless_modes()
        });

        // `workspaces` and `primary` can change what the same outputs show.
        if !resized && changed {
            self.sync_output_monitors();
        }
    }
}
