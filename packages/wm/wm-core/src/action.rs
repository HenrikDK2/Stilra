/// Screen direction for focus, swap and floating nudge actions.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// Everything a key binding or command can trigger.
///
/// Workspace indices are zero-based.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Terminal,
    Launcher,
    /// Runs the command line at this index of `Keys::commands`.
    Spawn(usize),
    PanelClock,
    PanelStatus,
    NextKeyboardLayout,
    WorkspaceMode {
        workspace: usize,
        floating: bool,
    },
    Focus(Direction),
    Swap(Direction),
    Float,
    Fullscreen,
    CycleLayout {
        forward: bool,
    },
    Workspace(usize),
    Send(usize),
    Close,
    Exit,
    /// Picker in switch mode for the newest switchable share session.
    ShareSwitch,
    /// Toggle private mode: every capture stream shows the private card.
    SharePrivate,
    /// Stop every capture session.
    ShareStop,
    /// Picker in screenshot mode.
    Screenshot,
}

impl Action {
    /// Stable name used in traces; arguments are not included.
    pub fn name(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::PanelClock => "panel clock",
            Self::PanelStatus => "panel status",
            Self::NextKeyboardLayout => "keyboard-layout next",
            Self::WorkspaceMode { .. } => "workspace_mode",
            Self::Launcher => "launcher",
            Self::Spawn(_) => "spawn",
            Self::Focus(_) => "focus",
            Self::Swap(_) => "swap",
            Self::CycleLayout { forward: true } => "layout_next",
            Self::CycleLayout { forward: false } => "layout_previous",
            Self::Float => "float",
            Self::Fullscreen => "fullscreen",
            Self::Workspace(_) => "workspace",
            Self::Send(_) => "send",
            Self::Close => "close",
            Self::Exit => "exit",
            Self::ShareSwitch => "share switch",
            Self::SharePrivate => "share private",
            Self::ShareStop => "share stop",
            Self::Screenshot => "screenshot",
        }
    }
}
