//! What the fingers on the pad currently do.

use super::{POINTER_PX_PER_MM, Touchpad};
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
        start_angle: f64,
    },
    Hold {
        fingers: u32,
        travel_mm: f64,
    },
    Swipe,
}

fn separation(pair: ((f64, f64), (f64, f64))) -> (f64, f64) {
    let ((ax, ay), (bx, by)) = pair;
    let (dx, dy) = (bx - ax, by - ay);

    (dx.hypot(dy).max(1.0), dy.atan2(dx).to_degrees())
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
                let (start_distance, start_angle) =
                    self.slots.pair().map_or((1.0, 0.0), separation);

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
            Mode::Undecided { .. } => self.decide(dx, dy, out),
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

        let (distance, _) = separation(now);
        let (last_distance, _) = separation(before);
        *scrolled_mm += dx.hypot(dy);
        *spread_mm += (distance - last_distance).abs() / self.geometry.units_per_mm_x;

        if *scrolled_mm < DECIDE_MM && *spread_mm < DECIDE_MM {
            return;
        }

        if *spread_mm > *scrolled_mm {
            let (start_distance, start_angle) = (*start_distance, *start_angle);

            self.tap.spend();
            self.mode = Mode::Pinch {
                start_distance,
                start_angle,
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
                start_angle,
            },
            Some(pair),
        ) = (self.mode, self.slots.pair())
        else {
            return;
        };

        let (distance, angle) = separation(pair);

        out(Event::PinchUpdate {
            dx: dx * POINTER_PX_PER_MM,
            dy: dy * POINTER_PX_PER_MM,
            scale: distance / start_distance,
            rotation: angle - start_angle,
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
