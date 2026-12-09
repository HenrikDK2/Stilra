//! Settings of one named `output NAME { ... }` block.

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

/// One `output NAME { ... }` block. Unset fields fall back to the
/// unnamed `output { ... }` block or the backend default.
///
/// ```text
/// use wm_core::config::Config;
///
/// let source = "output WM-2 {\n scale = 2\n position = 1920,0\n}\n";
/// let config = Config::parse(source, 0).unwrap();
/// let output = config.named_output("WM-2").unwrap();
/// assert_eq!(output.scale_120, Some(240));
/// assert_eq!(output.position, Some((1920, 0)));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedOutput {
    pub name: String,
    /// `enabled = no` turns the output off.
    pub enabled: bool,
    /// Scale in 120ths.
    pub scale_120: Option<u32>,
    /// Top-left corner in the global logical space.
    pub position: Option<(i32, i32)>,
    pub mode: Option<Mode>,
    /// `hdr = on|auto|off`; `None` takes `output { hdr }`, else follows the
    /// output's capabilities.
    pub hdr: Option<super::HdrMode>,
    pub vrr: Option<Vrr>,
    pub transform: stilra_scale::Transform,
}

impl NamedOutput {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            enabled: true,
            scale_120: None,
            position: None,
            mode: None,
            hdr: None,
            vrr: None,
            transform: Default::default(),
        }
    }
}

impl super::Config {
    /// Settings of the `output NAME { ... }` block for `name`, if any.
    pub fn named_output(&self, name: &str) -> Option<&NamedOutput> {
        self.named_outputs.iter().find(|output| output.name == name)
    }
}
