//! The SDR output stage and its hold on the CRTC color tables. No `State`.

use std::rc::Rc;
use std::sync::Arc;
use stilra_color::{IccGrid, IccProfile, IccSdr, Transform};
use wm_kms_plan::sdr::transform;
use wm_kms_plan::sdr_lut::{Caps, Tables};
use wm_settings::config::ColorTuning;

pub struct SdrOutput {
    pub tuning: ColorTuning,
    pub profile: Option<IccProfile>,
    /// Night light color temperature in kelvin; `None` is neutral.
    pub temperature: Option<f32>,
    pub transform: Transform,
    /// Device code of each converted code, per channel (ICC tone response).
    pub lut: Rc<[u8; 1024]>,
    icc: Option<Arc<IccGrid>>,
}

impl SdrOutput {
    #[must_use]
    pub fn new(tuning: ColorTuning, temperature: Option<f32>, profile: Option<IccProfile>) -> Self {
        let transform = transform(&tuning, temperature, &profile);
        let correction = profile
            .as_ref()
            .filter(|p| !p.has_lut())
            .and_then(IccProfile::gamma22_correction);
        let lut = Rc::new(std::array::from_fn(|byte| {
            let code = byte / 4;

            match byte % 4 {
                3 => 255,
                channel => correction
                    .as_ref()
                    .map_or(code as u8, |table| table[2 - channel][code]),
            }
        }));

        let icc = profile
            .as_ref()
            .and_then(|p| IccSdr::new(p, &transform))
            .map(|icc| icc.grid().clone());

        Self {
            transform,
            lut,
            icc,
            tuning,
            profile,
            temperature,
        }
    }

    #[must_use]
    pub fn icc_grid(&self) -> Option<&Arc<IccGrid>> {
        self.icc.as_ref()
    }

    /// CRTC tables showing this stage at its current temperature, when `caps` can.
    #[must_use]
    pub fn hardware_tables(&self, caps: Caps) -> Option<Tables> {
        wm_kms_plan::sdr_lut::tables(&self.tuning, self.temperature, &self.profile, caps)
    }

    #[must_use]
    pub fn config(&self) -> (ColorTuning, Option<IccProfile>) {
        (self.tuning.clone(), self.profile.clone())
    }

    #[must_use]
    pub fn is_config(&self, (tuning, profile): &(ColorTuning, Option<IccProfile>)) -> bool {
        self.tuning == *tuning && self.profile == *profile
    }
}

#[derive(Default)]
pub struct SdrHardware {
    pub caps: Option<Caps>,
    /// The software stage while the CRTC tables show it.
    pub parked: Option<Box<SdrOutput>>,
    /// The CRTC holds non-bypass tables.
    pub active: bool,
    pub pending: Option<Pending>,
    /// The configuration a TEST_ONLY refused; retried only after it changes.
    pub refused: Option<(ColorTuning, Option<IccProfile>)>,
}

/// Tables for the next commit; `None` tables write bypass (0) blobs.
pub struct Pending {
    pub tables: Option<Tables>,
    /// Validate with TEST_ONLY first: a configuration change, not a fade step.
    pub test: bool,
}

impl SdrHardware {
    /// A software stage is parked on the CRTC tables.
    #[inline]
    #[must_use]
    pub fn parked(&self) -> bool {
        self.parked.is_some()
    }

    #[inline]
    pub fn parked_mut(&mut self) -> Option<&mut SdrOutput> {
        self.parked.as_deref_mut()
    }
}
