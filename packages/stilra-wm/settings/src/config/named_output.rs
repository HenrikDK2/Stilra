//! Settings of one named `output NAME { ... }` block.

use crate::workspace::WorkspaceSet;

/// Mode requested for an output: size in physical pixels and refresh rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub width: i32,
    pub height: i32,
    /// Refresh rate in millihertz; `None` picks the best rate for the size.
    pub refresh_mhz: Option<i32>,
}

/// Variable refresh policy for a compatible KMS output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Vrr {
    Off,
    On,
    #[default]
    Auto,
}

impl Vrr {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "on" => Some(Self::On),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

/// Which workspaces a monitor may show (`output { workspaces }`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkspaceMode {
    /// Any monitor shows any workspace.
    #[default]
    Free,
    /// Monitor 1 owns workspace 1, monitor 2 owns workspace 2, and so on.
    Numbered,
}

/// One `output NAME { ... }` block. Unset fields fall back to the
/// unnamed `output { ... }` block or the backend default.
///
/// ```text
/// use wm_settings::config::Config;
///
/// let source = "output WM-2 {\n scale = 2\n position = 1920,0\n}\n";
/// let config = Config::parse(source, 0).unwrap();
/// let output = config.named_output("WM-2").unwrap();
/// assert_eq!(output.scale_120, Some(240));
/// assert_eq!(output.position, Some((1920, 0)));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedOutput {
    /// Connector, or make, model and serial.
    pub name: String,
    /// `enabled = no` turns the output off.
    pub enabled: Option<bool>,
    /// Scale in 120ths.
    pub scale_120: Option<u32>,
    /// Top-left corner in the global logical space.
    pub position: Option<(i32, i32)>,
    pub mode: Option<Mode>,
    /// `hdr = on|auto|off`; `None` takes `output { hdr }`, else follows the
    /// output's capabilities.
    pub hdr: Option<super::HdrMode>,
    pub vrr: Option<Vrr>,
    pub transform: Option<stilra_scale::Transform>,
    /// `primary = yes`.
    pub primary: bool,
    /// `workspaces = 1 4 7`: only this monitor shows these.
    pub workspaces: WorkspaceSet,
}

impl NamedOutput {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            enabled: None,
            scale_120: None,
            position: None,
            mode: None,
            hdr: None,
            vrr: None,
            transform: None,
            primary: false,
            workspaces: WorkspaceSet::default(),
        }
    }
}

impl NamedOutput {
    /// One setting as an `output` block would have it. The error is ready to show.
    pub fn from_setting(key: &str, value: &str) -> Result<Self, super::Diagnostic> {
        const NAME: &str = "any";
        let source = format!("output {NAME} {{\n{key} = {value}\n}}\n");

        match super::Config::parse(&source, crate::keymap::Mods::SUPER) {
            Ok(config) => Ok(config
                .named_output(NAME)
                .cloned()
                .unwrap_or_else(|| Self::new(NAME))),
            Err(mut errors) => Err(errors.swap_remove(0)),
        }
    }

    /// These settings, with `other` for the ones unset here.
    pub fn or(self, other: &Self) -> Self {
        Self {
            name: self.name,
            enabled: self.enabled.or(other.enabled),
            scale_120: self.scale_120.or(other.scale_120),
            position: self.position.or(other.position),
            mode: self.mode.or(other.mode),
            hdr: self.hdr.or(other.hdr),
            vrr: self.vrr.or(other.vrr),
            transform: self.transform.or(other.transform),
            primary: self.primary || other.primary,
            workspaces: if self.workspaces.is_empty() {
                other.workspaces
            } else {
                self.workspaces
            },
        }
    }
}

/// The settings of the monitor `description` (make, model and serial) on `connector`.
/// A block can name it either way. With one of each, a setting in the block that names
/// the monitor wins over the one that names the connector.
pub fn monitor_settings(
    named: &[NamedOutput],
    connector: &str,
    description: &str,
) -> Option<NamedOutput> {
    let block = |name: &str| named.iter().find(|output| output.name == name);
    let by_connector = block(connector);

    match (block(description), by_connector) {
        (Some(monitor), Some(port)) => Some(monitor.clone().or(port)),
        (one, other) => one.or(other).cloned(),
    }
}

impl super::Config {
    /// Settings of the `output NAME { ... }` block for `name`, if any.
    pub fn named_output(&self, name: &str) -> Option<&NamedOutput> {
        self.named_outputs.iter().find(|output| output.name == name)
    }
}
