//! Settings that pick monitors.

use crate::command_words;

/// Monitors something is shown on, such as `panel { outputs }`.
///
/// ```
/// use stilra_config::MonitorChoice;
///
/// let choice = MonitorChoice::parse("DP-1 \"ACM Wide 27 42\"").unwrap();
/// assert!(choice.includes("DP-1", "", false));
/// assert!(choice.includes("DP-7", "ACM Wide 27 42", false));
/// assert!(!choice.includes("DP-7", "ACM Wide 27 43", true));
/// assert!(MonitorChoice::parse("primary").unwrap().includes("DP-7", "", true));
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MonitorChoice {
    #[default]
    All,
    Primary,
    /// Connectors, or make, model and serial.
    Named(Vec<String>),
}

impl MonitorChoice {
    /// Reads `all`, `primary` or names; a name with spaces stands in double quotes.
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let names = command_words(value)?;

        Ok(match names.as_slice() {
            [word] if word == "all" => Self::All,
            [word] if word == "primary" => Self::Primary,
            _ => Self::Named(names),
        })
    }

    /// Whether the choice names the monitor `description` (make, model and serial) on
    /// `connector`.
    pub fn includes(&self, connector: &str, description: &str, primary: bool) -> bool {
        match self {
            Self::All => true,
            Self::Primary => primary,
            Self::Named(names) => names
                .iter()
                .any(|name| name == connector || name == description),
        }
    }
}
