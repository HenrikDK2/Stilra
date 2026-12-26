//! Focus indicator settings: how keyboard focus is marked and when.

/// How the focused window is marked while the indicator is visible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndicatorStyle {
    /// The window outline takes the active color.
    Outline,
    /// A small bar at the top center of the window.
    #[default]
    Handle,
}

/// When the indicator is visible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndicatorMode {
    /// Briefly after keyboard focus changes and while the WM modifier is held.
    #[default]
    ContextAware,
    /// Whenever a window is focused.
    Always,
    /// Never.
    Disabled,
}

impl IndicatorStyle {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "outline" => Some(Self::Outline),
            "handle" => Some(Self::Handle),
            _ => None,
        }
    }
}

impl IndicatorMode {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "context" | "@default" => Some(Self::ContextAware),
            "always" => Some(Self::Always),
            "off" => Some(Self::Disabled),
            _ => None,
        }
    }
}

/// `focus-indicator` and `focus-indicator-style`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusIndicator {
    pub style: IndicatorStyle,
    pub mode: IndicatorMode,
}
