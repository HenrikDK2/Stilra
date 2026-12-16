//! Enter, exit and reflow timelines for toast cards, in distance-from-anchor space.

use stilra_app::motion::{MotionPreference, Transition};
use stilra_ui::Rect;

const ENTER_MS: u64 = 240;
const EXIT_MS: u64 = 190;
const REFLOW_MS: u64 = 260;
/// Neighbours start gliding just after a card leaves, so the motion reads as one chain.
const REFLOW_LAG_MS: u64 = 40;
/// Logical distance a card travels while it settles in.
pub const SLIDE: i32 = 48;
/// A card that pushes others down waits until they have mostly cleared its slot.
const PUSH_LAG_MS: u64 = 60;
/// Shorter travel on the way out: the fade does most of the work.
const EXIT_SLIDE: i32 = 24;

/// Side of the surface the stack is anchored to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Left,
    Right,
    Vertical,
}

/// A card's current position: `y` is the distance from the anchor edge.
#[derive(Debug, PartialEq)]
pub struct Pose<'a, P> {
    pub id: u32,
    pub area: Rect,
    pub dx: i32,
    pub alpha: u8,
    pub leaving: bool,
    pub payload: &'a P,
}

struct Track<P> {
    id: u32,
    area: Rect,
    from_y: i32,
    moved: Transition,
    born: Transition,
    gone: Option<Transition>,
    payload: P,
}

pub struct Motion<P> {
    tracks: Vec<Track<P>>,
    /// Nanoseconds per second of animation; zero under reduced motion.
    pub(crate) unit: u64,
    pub edge: Edge,
}

impl<P: Clone> Motion<P> {
    pub fn new(edge: Edge) -> Self {
        Self::with(edge, MotionPreference::session().duration_ns(1000))
    }

    /// Re-read the session's reduced-motion and speed settings.
    pub fn refresh(&mut self) {
        self.unit = MotionPreference::session().duration_ns(1000);
    }

    pub fn with(edge: Edge, unit: u64) -> Self {
        Self {
            tracks: Vec::new(),
            unit,
            edge,
        }
    }

    fn transition(&self, now: u64, millis: u64) -> Transition {
        Transition::new(now, millis * self.unit / 1000)
    }

    fn lagged(&self, now: u64, millis: u64) -> Transition {
        Transition::new(
            now + REFLOW_LAG_MS * self.unit / 1000,
            millis * self.unit / 1000,
        )
    }

    fn y(track: &Track<P>, now: u64) -> i32 {
        let t = track.moved.ease_out_quart(now);
        track.from_y + ((track.area.y - track.from_y) as f32 * t).round() as i32
    }

    /// Reconcile the tracks with the cards of the new layout, newest first.
    pub fn sync(&mut self, now: u64, live: Vec<(u32, Rect, P)>) {
        let displaced = live.iter().any(|(id, area, _)| {
            // perf-ok: small bounded `tracks`; linear scan beats building an index
            self.tracks
                .iter()
                .any(|track| track.id == *id && track.area != *area && track.gone.is_none())
        });
        let enter = if displaced {
            Transition::new(
                now + PUSH_LAG_MS * self.unit / 1000,
                ENTER_MS * self.unit / 1000,
            )
        } else {
            self.transition(now, ENTER_MS)
        };
        let exit = self.transition(now, EXIT_MS);

        for track in &mut self.tracks {
            // perf-ok: small bounded `live`; linear scan beats building an index
            if !live.iter().any(|(id, ..)| *id == track.id) && track.gone.is_none() {
                track.gone = Some(exit);
            }
        }

        // Neighbours close a gap just after the card fades; arrivals push at once, so the
        // newcomer never overlaps the card it displaces.
        let reflow = if self.tracks.iter().any(|track| track.gone.is_some()) {
            self.lagged(now, REFLOW_MS)
        } else {
            self.transition(now, REFLOW_MS)
        };

        // Payloads move into the tracks; `live` is a fresh snapshot nobody else reads.
        for (id, area, payload) in live {
            // perf-ok: small bounded `tracks`; linear scan beats building an index
            let known = self.tracks.iter().position(|t| t.id == id);

            if let Some(track) = known.map(|i| &mut self.tracks[i]) {
                track.gone = None;
                track.payload = payload;

                if track.area != area {
                    track.from_y = Self::y(track, now);
                    track.moved = reflow;
                    track.area = area;
                }
            } else {
                self.tracks.push(Track {
                    id,
                    area,
                    from_y: area.y,
                    moved: Transition::new(now, 0),
                    born: enter,
                    gone: None,
                    payload,
                });
            }
        }

        self.tracks
            .retain(|track| track.gone.is_none_or(|gone| gone.active(now)));
    }

    pub fn active(&self, now: u64) -> bool {
        self.tracks.iter().any(|track| {
            track.moved.active(now)
                || track.born.active(now)
                || track.gone.is_some_and(|gone| gone.active(now))
        })
    }

    /// Distance from the anchor that covers every position of the running transitions.
    pub fn extent(&self, now: u64) -> i32 {
        self.tracks
            .iter()
            .map(|track| {
                let moving = track.moved.active(now);
                let top = if moving { track.from_y } else { 0 };
                (track.area.bottom()).max(top + track.area.height)
            })
            .max()
            .unwrap_or(0)
    }

    pub fn poses(&self, now: u64) -> Vec<Pose<'_, P>> {
        self.tracks
            .iter()
            .map(|track| {
                // Position and opacity run on separate curves: the card glides in on a soft
                // landing while it materialises, and leaves by fading faster than it moves.
                let (place, fade, reach, leaving) = match track.gone {
                    Some(gone) => (
                        1.0 - gone.ease_in_cubic(now),
                        1.0 - gone.ease_out_cubic(now),
                        EXIT_SLIDE,
                        true,
                    ),
                    None => (
                        track.born.ease_out_quart(now),
                        track.born.ease_out_cubic(now),
                        SLIDE,
                        false,
                    ),
                };

                let travel = ((1.0 - place) * reach as f32).round() as i32;
                let y = Self::y(track, now);

                let (dx, dy) = match self.edge {
                    Edge::Right => (travel, 0),
                    Edge::Left => (-travel, 0),
                    Edge::Vertical => (0, -travel),
                };

                Pose {
                    id: track.id,
                    area: Rect::new(track.area.x, y + dy, track.area.width, track.area.height),
                    dx,
                    alpha: (fade.clamp(0.0, 1.0) * 255.0).round() as u8,
                    leaving,
                    payload: &track.payload,
                }
            })
            .collect()
    }
}

/// Multiply a premultiplied ARGB pixel by `alpha`/255; 255 leaves it unchanged.
pub fn fade_pixel(pixel: u32, alpha: u8) -> u32 {
    fade_pair([pixel, 0], alpha)[0]
}

/// Two pixels at once: a channel pair per 16-bit lane, `(c * a + 127) / 255` rounded exactly
/// as `(t + 1 + (t >> 8)) >> 8`, which equals `t / 255` below 65535.
fn fade_pair(pixels: [u32; 2], alpha: u8) -> [u32; 2] {
    const LANES: u64 = 0x00ff_00ff_00ff_00ff;
    const ONES: u64 = 0x0001_0001_0001_0001;
    const HALF: u64 = 0x007f_007f_007f_007f;

    let scale = |lanes: u64| {
        let t = lanes * u64::from(alpha) + HALF;
        ((t + ONES + ((t >> 8) & LANES)) >> 8) & LANES
    };
    let both = u64::from(pixels[0]) | u64::from(pixels[1]) << 32;
    let out = scale(both & LANES) | scale((both >> 8) & LANES) << 8;

    [out as u32, (out >> 32) as u32]
}

/// Fade the physical rectangle `(x, y, w, h)` of a buffer `stride` pixels wide.
pub fn fade_rect(pixels: &mut [u32], stride: usize, (x, y, w, h): (i32, i32, i32, i32), alpha: u8) {
    if alpha == 255 {
        return;
    }

    let rows = pixels.len() / stride.max(1);
    let (x0, x1) = (x.max(0) as usize, ((x + w).max(0) as usize).min(stride));
    let (y0, y1) = (y.max(0) as usize, ((y + h).max(0) as usize).min(rows));

    for row in y0..y1 {
        let span = &mut pixels[row * stride + x0..row * stride + x1.max(x0)];
        let (pairs, tail) = span.as_chunks_mut::<2>();

        for pair in pairs {
            *pair = fade_pair(*pair, alpha);
        }

        for pixel in tail {
            *pixel = fade_pixel(*pixel, alpha);
        }
    }
}

/// Keep fades on the same timeline as the cards, without recomposing the stack.
#[derive(Default)]
pub struct ActionTint {
    feedback: stilra_ui::interact::PointerFeedback<(u32, usize)>,
    last: u64,
    sample: u64,
    pub pending: bool,
}

impl ActionTint {
    pub fn step(&mut self, key: Option<(u32, usize)>, pressed: bool, now: u64, unit: u64) -> bool {
        // Scale deltas, so a speed change cannot move the feedback clock backwards.
        let elapsed = now.saturating_sub(self.last);
        self.last = now;
        if unit == 0 {
            self.feedback = Default::default();
            self.feedback.update(key, pressed, 0);
            self.sample = 1_000_000_000;
        } else {
            self.sample = self
                .sample
                .saturating_add((u128::from(elapsed) * 1_000_000_000 / u128::from(unit)) as u64);
            self.feedback.update(key, pressed, self.sample);
        }
        self.pending = self.feedback.moving(self.sample, |_| true);
        self.pending
    }

    pub fn amount(&self, key: (u32, usize)) -> f32 {
        self.feedback.amount(key, self.sample)
    }
}

#[cfg(test)]
mod tests;

#[test]
fn action_tint_redirects_and_finishes_without_extra_frames() {
    let mut tint = ActionTint::default();
    let key = (12, 1);
    assert!(tint.step(Some(key), false, 0, 1_000_000_000));
    assert!(tint.step(Some(key), false, 40_000_000, 1_000_000_000));
    let half = tint.amount(key);
    assert!(half > 0. && half < 0.65);
    assert!(tint.step(None, false, 40_000_000, 1_000_000_000));
    assert_eq!(tint.amount(key), half);
    assert!(!tint.step(None, false, 120_000_000, 1_000_000_000));
    assert_eq!(tint.amount(key), 0.);
    assert!(!tint.step(Some(key), true, 120_000_000, 0));
    assert_eq!(tint.amount(key), 1.);
    assert_eq!(tint.amount((13, 1)), 0.);
}
