pub const STEP_PERCENT: i16 = 5;

/// Keyboard adjustments shared by dashboard and card sliders.
#[derive(Clone, Copy)]
pub enum SliderKey {
    Step(i16),
    Minimum,
    Maximum,
}

impl SliderKey {
    pub fn percent(self, current: u8) -> u8 {
        match self {
            Self::Step(delta) => (i16::from(current) + delta).clamp(0, 100) as u8,
            Self::Minimum => 0,
            Self::Maximum => 100,
        }
    }
}
