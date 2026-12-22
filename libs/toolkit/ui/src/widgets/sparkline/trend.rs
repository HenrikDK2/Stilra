use std::time::Duration;

#[derive(Clone, Copy)]
struct Vertex {
    at: Duration,
    from: (f64, f64),
    to: (f64, f64),
    gap: bool,
}

impl Vertex {
    fn position(self, phase: f64) -> (f64, f64) {
        if phase == 1. {
            return self.to;
        }
        (
            self.from.0 + phase * (self.to.0 - self.from.0),
            self.from.1 + phase * (self.to.1 - self.from.1),
        )
    }
}

/// Presentation state of one auto-fitting sparkline. Coordinates stay
/// independent of pixel size, including while resizing mid-transition.
///
/// ```
/// use std::time::Duration;
/// use stilra_ui::widgets::SparklineTrend;
/// let mut trend = SparklineTrend::default();
/// trend.update([(Duration::ZERO, Some(0.5))].into_iter(), Duration::from_secs(4), 1.);
/// ```
#[derive(Default)]
pub struct SparklineTrend {
    vertices: Vec<Vertex>,
    next: Vec<Vertex>,
    end: Option<Duration>,
    phase: f64,
}

impl SparklineTrend {
    /// Pass real observations (oldest first), normalized vertically.
    /// Missing intervals break the path. Set phase to one for a static plot.
    pub fn update(
        &mut self,
        samples: impl DoubleEndedIterator<Item = (Duration, Option<f64>)> + Clone,
        max_gap: Duration,
        phase: f64,
    ) {
        let end = samples.clone().next_back().map(|(at, _)| at);
        if self.end != end || phase == 1. {
            self.retarget(samples, max_gap, phase < 1.);
            self.end = end;
        }
        self.phase = phase;
    }

    fn retarget(
        &mut self,
        samples: impl DoubleEndedIterator<Item = (Duration, Option<f64>)> + Clone,
        max_gap: Duration,
        moving: bool,
    ) {
        let valid = samples.map(|(at, v)| (at, v.filter(|n| n.is_finite())));
        let Some((first, _)) = valid.clone().find(|(_, v)| v.is_some()) else {
            self.vertices.clear();
            return;
        };
        let last = valid.clone().next_back().expect("a first sample exists").0;
        let span = last.saturating_sub(first).as_secs_f64();
        self.next.clear();
        // Keep the outgoing segment until its trailing end reaches the
        // left edge. At a refresh, start from the last displayed geometry.
        let mut old = self.vertices.iter().copied().peekable();
        while let Some(v) = old.next_if(|v| v.at < first) {
            if moving
                && span > 0.
                && old
                    .peek()
                    .is_some_and(|next| next.position(self.phase).0 > 0.)
            {
                let from = v.position(self.phase);
                self.next.push(Vertex {
                    from,
                    to: (-first.saturating_sub(v.at).as_secs_f64() / span, from.1),
                    ..v
                });
            }
        }
        let mut missing = false;
        for (at, value) in valid.skip_while(|(at, _)| *at < first) {
            let Some(value) = value else {
                missing = true;
                continue;
            };
            let previous = self.next.last();
            let gap = missing || previous.is_some_and(|p| at.saturating_sub(p.at) > max_gap);
            missing = false;
            let x = if span == 0. {
                0.
            } else {
                at.saturating_sub(first).as_secs_f64() / span
            };
            let to = (x, 0.05 + 0.87 * value.clamp(0., 1.));
            let from = if let Some(v) = old.next_if(|v| v.at == at) {
                v.position(self.phase)
            } else if let Some(v) = previous
                && !gap
            {
                (1., v.from.1)
            } else {
                to
            };
            self.next.push(Vertex { at, from, to, gap });
        }
        std::mem::swap(&mut self.vertices, &mut self.next);
    }

    /// A flat or unavailable trace needs no extra frames.
    pub fn moving(&self) -> bool {
        self.phase < 1.
            && (self.vertices.iter().any(|v| v.from.1 != v.to.1)
                || self.vertices.windows(2).any(|p| {
                    (p[0].to.1 != p[1].to.1 || p[1].gap)
                        && (p[0].from.0 != p[0].to.0 || p[1].from.0 != p[1].to.0)
                }))
    }

    pub(super) fn points(&self) -> impl Iterator<Item = Option<(f64, f64)>> + '_ {
        let guide = match self.vertices.as_slice() {
            [v] if Some(v.at) == self.end => Some(Some((1., v.to.1))),
            _ => None,
        };
        self.vertices
            .iter()
            .flat_map(|v| {
                let point = v.position(self.phase);
                v.gap
                    .then_some(None)
                    .into_iter()
                    .chain(std::iter::once(Some(point)))
            })
            .chain(guide)
    }
}
