/// Calibration screens, shown in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Live HDR SDR-white slider over a gray ramp and a test picture.
    SdrMatch,
    PaperWhite,
    Peak,
    BlackLevel,
}

/// Allowed range and key-press increment of the value a step edits.
pub struct AdjustRule {
    pub min: i32,
    pub max: i32,
    pub increment: i32,
}

impl Step {
    /// Position of this step's value in the calibration value array.
    pub fn value_index(self) -> usize {
        match self {
            Step::SdrMatch | Step::PaperWhite => 0,
            Step::Peak => 1,
            Step::BlackLevel => 2,
        }
    }

    /// The step after this one, or `None` after the last step.
    pub fn next(self) -> Option<Step> {
        match self {
            Step::SdrMatch => Some(Step::PaperWhite),
            Step::PaperWhite => Some(Step::Peak),
            Step::Peak => Some(Step::BlackLevel),
            Step::BlackLevel => None,
        }
    }

    pub fn adjust_rule(self) -> AdjustRule {
        match self {
            Step::SdrMatch | Step::PaperWhite => AdjustRule {
                min: 80,
                max: 400,
                increment: 1,
            },
            Step::Peak => AdjustRule {
                min: 100,
                max: 10000,
                increment: 50,
            },
            Step::BlackLevel => AdjustRule {
                min: 0,
                max: 1000,
                increment: 50,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdr_match_comes_first_and_edits_the_reference_white() {
        assert_eq!(Step::SdrMatch.value_index(), Step::PaperWhite.value_index());
        assert_eq!(Step::SdrMatch.next(), Some(Step::PaperWhite));
    }
}
