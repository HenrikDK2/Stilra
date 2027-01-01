/// Which clock frames follow and how many were drawn.
#[derive(Default)]
pub struct FrameClock {
    /// Animations advance on presentation times instead of the wall clock.
    pub presentation: bool,
    pub fake_kms: bool,
    pub seq: u64,
    pub presentation_seq: u64,
}
