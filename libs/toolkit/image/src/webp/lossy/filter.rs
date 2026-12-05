use super::pixels::{Plane, clip};

pub(super) struct Filter {
    pub simple: bool,
    enabled: bool,
    levels: [[Strength; 2]; 4],
}

#[derive(Clone, Copy)]
pub(super) struct Strength {
    limit: i32,
    interior: i32,
    variance: i32,
    inner: bool,
}

impl Filter {
    pub(super) fn new(
        simple: bool,
        level: i32,
        sharpness: i32,
        segments: [i32; 4],
        reference: i32,
        subblock: i32,
    ) -> Self {
        let levels = segments.map(|segment| {
            std::array::from_fn(|small| {
                let level = (segment + reference + small as i32 * subblock).clamp(0, 63);

                let interior = if sharpness == 0 {
                    level
                } else {
                    (level >> if sharpness > 4 { 2 } else { 1 }).min(9 - sharpness)
                }
                .max(1);

                Strength {
                    limit: if level == 0 { 0 } else { 2 * level + interior },
                    interior,
                    variance: if level >= 40 {
                        2
                    } else {
                        i32::from(level >= 15)
                    },
                    inner: small != 0,
                }
            })
        });

        Self {
            simple,
            enabled: level != 0,
            levels,
        }
    }

    pub(super) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn strength(&self, segment: usize, small: bool, nonzero: bool) -> Strength {
        let mut strength = self.levels[segment][usize::from(small)];
        strength.inner |= nonzero;

        strength
    }
}

impl Strength {
    pub(super) fn apply(
        self,
        plane: &mut Plane,
        col: usize,
        row: usize,
        size: usize,
        simple: bool,
    ) {
        if self.limit == 0 {
            return;
        }

        let stride = plane.stride;
        let origin = row * size * stride + col * size;
        let data = &mut plane.samples;

        for (outer, across, along) in [(col, 1, stride), (row, stride, 1)] {
            if outer != 0 {
                self.edge(
                    data,
                    Span {
                        origin,
                        across,
                        along,
                        size,
                    },
                    simple,
                    true,
                );
            }

            if self.inner {
                for position in (4..size).step_by(4) {
                    let origin = origin + across * position;
                    self.edge(
                        data,
                        Span {
                            origin,
                            across,
                            along,
                            size,
                        },
                        simple,
                        false,
                    );
                }
            }
        }
    }

    fn edge(self, data: &mut [u8], span: Span, simple: bool, outer: bool) {
        let threshold = 2 * (self.limit + if outer { 4 } else { 0 }) + 1;

        for offset in 0..span.size {
            let midpoint = span.origin + offset * span.along;
            let step = span.across;
            let p0 = i32::from(data[midpoint - step]);
            let p1 = i32::from(data[midpoint - 2 * step]);
            let q0 = i32::from(data[midpoint]);
            let q1 = i32::from(data[midpoint + step]);
            let difference = q0 - p0;

            if 4 * difference.abs() + (p1 - q1).abs() > threshold {
                continue;
            }

            let two = if simple {
                true
            } else {
                let p2 = i32::from(data[midpoint - 3 * step]);
                let p3 = i32::from(data[midpoint - 4 * step]);
                let q2 = i32::from(data[midpoint + 2 * step]);
                let q3 = i32::from(data[midpoint + 3 * step]);
                let left = (p0 - p1).abs();
                let right = (q0 - q1).abs();

                if [
                    left,
                    right,
                    (p1 - p2).abs(),
                    (p2 - p3).abs(),
                    (q1 - q2).abs(),
                    (q2 - q3).abs(),
                ]
                .into_iter()
                .any(|change| change > self.interior)
                {
                    continue;
                }

                left.max(right) > self.variance
            };

            let impulse = 3 * difference + (p1 - q1).clamp(-128, 127);

            if two || !outer {
                let adjustment = if two { impulse } else { 3 * difference };
                let right = ((adjustment + 4) >> 3).clamp(-16, 15);
                let left = ((adjustment + 3) >> 3).clamp(-16, 15);
                data[midpoint - step] = clip(p0 + left);
                data[midpoint] = clip(q0 - right);

                if !two {
                    let delta = (right + 1) >> 1;
                    data[midpoint - 2 * step] = clip(p1 + delta);
                    data[midpoint + step] = clip(q1 - delta);
                }
            } else {
                let impulse = impulse.clamp(-128, 127);

                for (offset, weight) in [27, 18, 9].into_iter().enumerate() {
                    let delta = (weight * impulse + 63) >> 7;
                    let left = midpoint - (offset + 1) * step;
                    let right = midpoint + offset * step;
                    data[left] = clip(i32::from(data[left]) + delta);
                    data[right] = clip(i32::from(data[right]) - delta);
                }
            }
        }
    }
}

struct Span {
    origin: usize,
    across: usize,
    along: usize,
    size: usize,
}
