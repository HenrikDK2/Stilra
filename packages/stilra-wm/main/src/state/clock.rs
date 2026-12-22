/// Which clock frames follow and how many were drawn.
#[derive(Default)]
pub(crate) struct FrameClock {
    /// Animations advance on presentation times instead of the wall clock.
    pub(crate) presentation: bool,
    pub(crate) fake_kms: bool,
    pub(crate) seq: u64,
    pub(crate) presentation_seq: u64,
}
