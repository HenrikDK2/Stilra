//! Surface modes selected by the first argument after `surface`.

/// Behavior of the benchmark surface, chosen by the first argument after `surface`.
///
/// Unknown or missing names select `Still`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Commit one frame and then only react to configure events.
    Still,
    /// Commit a new frame on every frame callback.
    Animate,
    /// Animate and print the frame count once `progress_frames` callbacks arrived.
    Progress,
    /// Like `Progress`, but wait for a `start` line on stdin after the first frame.
    Gated,
    /// Animate and print a timestamp before every commit.
    Commits,
    /// Print `shown` per frame and commit the next one on a `next` stdin line.
    Step,
    /// Still surface that prints a timestamp for every key press.
    Keys,
    /// Like `Keys`, and also print `shown` once the first frame is visible.
    ReadyKeys,
}

impl Mode {
    pub(crate) fn parse(name: Option<&str>) -> Self {
        match name {
            Some("animate") => Self::Animate,
            Some("progress") => Self::Progress,
            Some("gated") => Self::Gated,
            Some("commits") => Self::Commits,
            Some("step") => Self::Step,
            Some("keys") => Self::Keys,
            Some("ready-keys") => Self::ReadyKeys,
            _ => Self::Still,
        }
    }

    pub(crate) fn animates(self) -> bool {
        matches!(
            self,
            Self::Animate | Self::Progress | Self::Gated | Self::Commits | Self::Step
        )
    }

    pub(crate) fn counts_progress(self) -> bool {
        matches!(self, Self::Progress | Self::Gated)
    }

    pub(crate) fn stamps_keys(self) -> bool {
        matches!(self, Self::Keys | Self::ReadyKeys)
    }

    /// One-shot work the next frame callback performs instead of committing.
    pub(crate) fn first_callback_action(self) -> FirstCallback {
        match self {
            Self::ReadyKeys => FirstCallback::ReportShown,
            Self::Gated => FirstCallback::WaitForStart,
            _ => FirstCallback::Commit,
        }
    }
}

/// What the next frame callback does; consumed after it ran once.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FirstCallback {
    /// Print `shown` and stop requesting callbacks.
    ReportShown,
    /// Block on a `start` stdin line, then commit.
    WaitForStart,
    /// Behave like every later callback.
    Commit,
}
