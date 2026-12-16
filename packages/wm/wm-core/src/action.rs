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
    Screenshot {
        full: bool,
    },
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
    WorkspaceOverview,
    Send(usize),
    Close,
    NextWindow,
    Exit,
    ProfileToggle,
    ProfileDump,
    /// Write the issue-report zip into HOME.
    IssueReport,
    /// Toggle private mode: every capture stream shows the private card.
    SharePrivate,
    /// Stop every capture session.
    ShareStop,
}

impl Action {
    /// Whether a client's keyboard shortcut inhibitor cannot take this action: the capture
    /// kill switches and the lock keep working so an app cannot hide a capture or the lock key.
    pub fn survives_inhibitor(self) -> bool {
        matches!(self, Self::SharePrivate | Self::ShareStop)
            || self == Self::Spawn(crate::keymap::LOCK_COMMAND)
    }

    /// Stable name used in traces; arguments are not included.
    pub fn name(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::PanelClock => "panel clock",
            Self::PanelStatus => "panel status",
            Self::Screenshot { full: false } => "screenshot region",
            Self::Screenshot { full: true } => "screenshot output",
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
            Self::WorkspaceOverview => "workspace overview",
            Self::Send(_) => "send",
            Self::Close => "close",
            Self::NextWindow => "window next",
            Self::Exit => "exit",
            Self::ProfileToggle => "profile toggle",
            Self::ProfileDump => "profile-dump",
            Self::IssueReport => "report",
            Self::SharePrivate => "share private",
            Self::ShareStop => "share stop",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::LOCK_COMMAND;

    #[test]
    fn only_the_kill_switches_and_the_lock_survive_an_inhibitor() {
        for action in [
            Action::SharePrivate,
            Action::ShareStop,
            Action::Spawn(LOCK_COMMAND),
        ] {
            assert!(action.survives_inhibitor(), "{}", action.name());
        }

        for action in [
            Action::Close,
            Action::Exit,
            Action::Workspace(1),
            Action::Spawn(LOCK_COMMAND + 1),
        ] {
            assert!(!action.survives_inhibitor(), "{}", action.name());
        }
    }
}
