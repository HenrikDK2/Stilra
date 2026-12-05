//! Highlight roll-off: the Hermite EETF in ITU-R BT.2390-7 §5.4.1, applied in PQ space.
use crate::curve::{pq_decode, pq_encode};

/// Precomputed EETF in normalized PQ units, where 0 is source black and 1 is source peak.
#[derive(Clone)]
pub(crate) struct Eetf {
    /// Source black level as a PQ signal.
    black: f32,
    /// PQ signal distance from source black to source peak.
    span: f32,
    /// Destination peak, normalized.
    maximum: f32,
    /// Start of the roll-off, normalized.
    knee: f32,
    /// Destination black lift, normalized.
    lift: f32,
}

impl Eetf {
    /// Maps source black..`source_peak` into destination black..`destination_peak`, all cd/m².
    pub(crate) fn new(
        source_black: f32,
        source_peak: f32,
        destination_black: f32,
        destination_peak: f32,
    ) -> Self {
        let black = pq_encode(source_black.min(destination_peak));
        let span = pq_encode(source_peak) - black;
        let maximum = (pq_encode(destination_peak) - black) / span;
        Self {
            black,
            span,
            maximum,
            knee: 1.5 * maximum - 0.5,
            lift: (pq_encode(destination_black) - black) / span,
        }
    }

    /// Black, span, maximum and lift, as the COLOR shader reads them.
    pub(crate) fn params(&self) -> [f32; 4] {
        [self.black, self.span, self.maximum, self.lift]
    }

    pub(crate) fn map(&self, nits: f32) -> f32 {
        let x = ((pq_encode(nits) - self.black) / self.span).clamp(0., 1.);
        let knee = self.knee;

        let rolled = if x < knee {
            x
        } else {
            // Cubic Hermite spline from (knee, knee) with slope 1 to (1, maximum) with slope 0.
            let t = (x - knee) / (1. - knee);
            let u = 1. - t;
            u * u * ((1. + 2. * t) * knee + t * (1. - knee)) + t * t * (3. - 2. * t) * self.maximum
        };
        let lifted = rolled + self.lift * (1. - rolled).powi(4);

        pq_decode(self.black + self.span * lifted)
    }
}
