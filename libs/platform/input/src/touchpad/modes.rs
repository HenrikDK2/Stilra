//! What the fingers on the pad currently do.

use super::{Geometry, POINTER_PX_PER_MM, Touchpad};
use crate::{Event, ScrollMethod};

/// Scroll pixels for one millimetre of finger travel.
const SCROLL_PX_PER_MM: f64 = 8.0;
/// Two fingers decide between scroll and pinch after this much travel.
const DECIDE_MM: f64 = 2.0;
/// Three or four fingers turn from hold to swipe after this much travel.
const SWIPE_START_MM: f64 = 3.0;
/// A lone finger right of this share of the width scrolls with edge scrolling.
const EDGE_SCROLL_FROM: f64 = 0.88;

#[derive(Debug, Clone, Copy)]
pub(super) enum Mode {
    Idle,
    Pointer,
    EdgeScroll,
    /// Two fingers; travel so far as scroll and as change of distance.
    Undecided {
        scrolled_mm: f64,
        spread_mm: f64,
        /// Finger distance and angle when the second finger touched down.
        start_distance: f64,
        start_angle: f64,
    },
    Scroll,
    Pinch {
        start_distance: f64,
        last_angle: f64,
    },
    Hold {
        fingers: u32,
        travel_mm: f64,
    },
    Swipe,
}

impl Geometry {
    /// Finger distance in mm and clockwise angle in degrees.
    fn separation(self, pair: ((f64, f64), (f64, f64))) -> (f64, f64) {
        let ((ax, ay), (bx, by)) = pair;
        let (dx, dy) = self.millimetres(bx - ax, by - ay);
        let unit = 1.0 / self.units_per_mm_x.max(self.units_per_mm_y);

        (dx.hypot(dy).max(unit), dy.atan2(dx).to_degrees())
    }
}

impl Touchpad {
    /// Closes the running gesture; `cancelled` when more fingers arrived.
    pub(super) fn end_mode(&mut self, cancelled: bool, out: &mut impl FnMut(Event)) {
        match self.mode {
            Mode::Scroll | Mode::EdgeScroll => out(Event::ScrollEnd),
            Mode::Pinch { .. } => out(Event::PinchEnd { cancelled }),
            Mode::Swipe => out(Event::SwipeEnd { cancelled }),
            Mode::Hold { .. } => out(Event::HoldEnd { cancelled }),
            _ => {}
        }
    }

    pub(super) fn start_mode(&mut self, count: usize, out: &mut impl FnMut(Event)) {
        self.mode = match count {
            1 if !self.drag.held() && self.edge_scroll_start() => Mode::EdgeScroll,
            1 => Mode::Pointer,
            2 => {
                let (start_distance, start_angle) = self
                    .slots
                    .pair()
                    .map_or((1.0, 0.0), |pair| self.geometry.separation(pair));

                Mode::Undecided {
                    scrolled_mm: 0.0,
                    spread_mm: 0.0,
                    start_distance,
                    start_angle,
                }
            }
            3 | 4 => {
                let fingers = count as u32;
                out(Event::HoldBegin { fingers });

                Mode::Hold {
                    fingers,
                    travel_mm: 0.0,
                }
            }
            _ => Mode::Idle,
        };
    }

    fn edge_scroll_start(&self) -> bool {
        let edge = self.geometry.width * EDGE_SCROLL_FROM;

        self.settings.scroll.method == ScrollMethod::Edge
            && self.slots.live().any(|slot| f64::from(slot.start_x) > edge)
    }

    /// Reports finger motion since the last frame under the current mode.
    pub(super) fn update(&mut self, elapsed_us: u64, out: &mut impl FnMut(Event)) {
        let (units_x, units_y) = self.slots.mean_motion();
        let (dx, dy) = self.geometry.millimetres(units_x, units_y);
        let travel = dx.hypot(dy);

        if travel == 0.0 && !matches!(self.mode, Mode::Pinch { .. } | Mode::Undecided { .. }) {
            return;
        }

        match self.mode {
            Mode::Pointer => {
                self.tap.travel(travel);
                let unaccelerated = (dx * POINTER_PX_PER_MM, dy * POINTER_PX_PER_MM);
                let (dx, dy) = self
                    .accel
                    .apply(unaccelerated.0, unaccelerated.1, elapsed_us);

                out(Event::Motion {
                    dx,
                    dy,
                    unaccelerated,
                });
            }
            Mode::EdgeScroll => self.scroll(0.0, dy, out),
            Mode::Scroll => self.scroll(dx, dy, out),
            Mode::Undecided { .. } => {
                self.tap.travel(travel);
                self.decide(dx, dy, out);
            }
            Mode::Pinch { .. } => self.pinch(dx, dy, out),
            Mode::Hold { .. } => self.hold(travel, out),
            Mode::Swipe => out(Event::SwipeUpdate {
                dx: dx * POINTER_PX_PER_MM,
                dy: dy * POINTER_PX_PER_MM,
            }),
            Mode::Idle => {}
        }
    }

    fn scroll(&mut self, dx: f64, dy: f64, out: &mut impl FnMut(Event)) {
        let direction = if self.settings.scroll.natural {
            -1.0
        } else {
            1.0
        };

        self.tap.spend();
        out(Event::Scroll {
            dx: dx * SCROLL_PX_PER_MM * direction,
            dy: dy * SCROLL_PX_PER_MM * direction,
        });
    }

    /// Two fingers: whichever of scroll and pinch travels first wins.
    fn decide(&mut self, dx: f64, dy: f64, out: &mut impl FnMut(Event)) {
        let (Some(now), Some(before)) = (self.slots.pair(), self.slots.reference_pair()) else {
            return;
        };

        let Mode::Undecided {
            scrolled_mm,
            spread_mm,
            start_distance,
            start_angle,
        } = &mut self.mode
        else {
            return;
        };

        let (distance, _) = self.geometry.separation(now);
        let (last_distance, _) = self.geometry.separation(before);
        *scrolled_mm += dx.hypot(dy);
        *spread_mm += (distance - last_distance).abs();

        if *scrolled_mm < DECIDE_MM && *spread_mm < DECIDE_MM {
            return;
        }

        if *spread_mm > *scrolled_mm {
            let (start_distance, start_angle) = (*start_distance, *start_angle);

            self.tap.spend();
            self.mode = Mode::Pinch {
                start_distance,
                last_angle: start_angle,
            };
            out(Event::PinchBegin { fingers: 2 });
            self.pinch(dx, dy, out);
        } else if self.settings.scroll.method == ScrollMethod::TwoFinger {
            self.mode = Mode::Scroll;
            self.scroll(dx, dy, out);
        } else {
            *scrolled_mm = 0.0;
            *spread_mm = 0.0;
        }
    }

    fn pinch(&mut self, dx: f64, dy: f64, out: &mut impl FnMut(Event)) {
        let (
            Mode::Pinch {
                start_distance,
                last_angle,
            },
            Some(pair),
        ) = (&mut self.mode, self.slots.pair())
        else {
            return;
        };

        let (distance, angle) = self.geometry.separation(pair);

        // Wayland scale is absolute, but each turn starts at the last update.
        let rotation = (angle - *last_angle + 180.0).rem_euclid(360.0) - 180.0;
        *last_angle = angle;

        out(Event::PinchUpdate {
            dx: dx * POINTER_PX_PER_MM,
            dy: dy * POINTER_PX_PER_MM,
            scale: distance / *start_distance,
            rotation,
        });
    }

    fn hold(&mut self, travel_mm: f64, out: &mut impl FnMut(Event)) {
        let Mode::Hold {
            fingers,
            travel_mm: total,
        } = &mut self.mode
        else {
            return;
        };

        *total += travel_mm;

        if *total < SWIPE_START_MM {
            return;
        }

        let fingers = *fingers;

        self.tap.spend();
        self.mode = Mode::Swipe;
        out(Event::HoldEnd { cancelled: true });
        out(Event::SwipeBegin { fingers });
    }
}

#[cfg(test)]
mod tests {
    use crate::{Event, Raw, Settings, Touchpad, codes::*};

    #[test]
    fn pinch_reports_incremental_turns_and_absolute_scale_on_unequal_axes() {
        let mut pad = Touchpad::new(Settings::default(), 1000, 10, 20);
        let mut updates = Vec::new();
        // Half the separation in mm. Cross the angle wrap, pause, then reverse.
        let frames = [(0, 8), (-9, 12), (-15, 0), (-9, -12), (-9, -12), (-15, 0)];

        for (frame, (x, y)) in frames.into_iter().enumerate() {
            let mut feed = |kind, code, value| {
                let raw = Raw {
                    time_us: frame as u64 * 8_000,
                    kind,
                    code,
                    value,
                };

                pad.event(raw, &mut |event| {
                    if let Event::PinchUpdate {
                        rotation, scale, ..
                    } = event
                    {
                        updates.push((rotation, scale));
                    }
                });
            };

            for (slot, sign) in [(0, -1), (1, 1)] {
                feed(EV_ABS, ABS_MT_SLOT, slot);
                if frame == 0 {
                    feed(EV_ABS, ABS_MT_TRACKING_ID, slot + 1);
                }
                feed(EV_ABS, ABS_MT_POSITION_X, 500 + sign * x * 10);
                feed(EV_ABS, ABS_MT_POSITION_Y, 600 + sign * y * 20);
            }
            feed(EV_SYN, SYN_REPORT, 0);
        }

        let turns = [36.87, 53.13, 53.13, 0.0, -53.13];
        assert_eq!(updates.len(), turns.len());
        for ((rotation, scale), expected) in updates.into_iter().zip(turns) {
            assert!((rotation - expected).abs() < 0.01, "rotation {rotation}");
            assert!((scale - 1.875).abs() < 1e-6, "scale {scale}");
        }
    }
}
