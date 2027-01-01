//! What the user wants of each monitor: the `output` blocks of the config, and changes
//! made with `stilra output` that hold until those blocks change.
use wm_desktop_model::focus::{WorkspaceRules, WorkspaceSet};
use wm_output::outputs::{self, Output};
use wm_settings::config::{Config, NamedOutput, WorkspaceMode, XwaylandScale};

/// Kept for monitors that connect later.
#[derive(Default)]
pub struct MonitorSettings {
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
    pub fn configure(&mut self, config: &Config) -> bool {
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
    pub fn change(&mut self, output: &Output, change: NamedOutput) {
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

    pub fn of(&self, output: &Output) -> Option<NamedOutput> {
        output.settings(&self.named)
    }

    /// The blocks in force, changes made at runtime included.
    pub fn named(&self) -> &[NamedOutput] {
        &self.named
    }

    /// Name of the config block that decides about `output`.
    pub fn block_of<'a>(&self, output: &'a Output) -> &'a str {
        let by_monitor = |named: &NamedOutput| named.name == output.description;

        if self.configured.iter().any(by_monitor) {
            &output.description
        } else {
            &output.name
        }
    }

    /// Names of the config blocks with `primary = yes`.
    pub fn primary_blocks(&self) -> Vec<String> {
        self.configured
            .iter()
            .filter(|named| named.primary)
            .map(|named| named.name.clone())
            .collect()
    }

    /// Index of the primary output among the connected ones.
    pub fn primary(&self, outputs: &[Output]) -> usize {
        outputs::primary(outputs, &self.named)
    }

    /// How the connected `outputs` divide the workspaces.
    pub fn rules(&self, outputs: &[Output]) -> WorkspaceRules {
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

    /// `output { scale }` in 120ths and the X11 scale mode.
    pub fn scales(&self) -> (Option<u32>, XwaylandScale) {
        (self.scale_120, self.xwayland)
    }
}
