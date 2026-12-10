//! Applies the display's ICC correction to composed PQ damage.

use stilra_color::{IccPq, IccProfile};

pub(super) struct HdrIcc {
    profile: IccProfile,
    pub(super) correction: IccPq,
}

impl HdrIcc {
    pub fn new(profile: IccProfile, peak: f32) -> Option<Self> {
        let correction = IccPq::new(&profile, peak)?;
        Some(Self {
            profile,
            correction,
        })
    }

    pub fn profile(&self) -> &IccProfile {
        &self.profile
    }
}
