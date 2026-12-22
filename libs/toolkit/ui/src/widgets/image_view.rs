//! Image navigation and presentation over decoded pictures. Decoding, the clock and
//! input adaptation belong to the host; it feeds this view through [`ImageSource`].

mod input;
mod layout;
mod motion;
mod paint;
mod pan;
#[cfg(test)]
mod pointer_tests;
mod swipe;
#[cfg(test)]
mod switch_tests;
#[cfg(test)]
mod tests;
mod zoom;
#[cfg(test)]
mod zoom_scale_tests;
#[cfg(test)]
mod zoom_tests;

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

use motion::{Heading, Motion};
use pan::Pan;
use stilra_raster::Pyramid;
use zoom::Zoom;

pub use layout::Layout;
pub use motion::{ImageMotion, TransitionStyle};

use crate::{Scale, scroll::AxisFrame};

/// A decoded image: straight-alpha 0xAARRGGBB pixels, row-major.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    /// Filtered reductions. Decoders build them off the UI thread with
    /// [`Pyramid::build`]; left empty, they are built when first drawn small.
    pub levels: Pyramid,
}

/// The host side of an [`ImageView`]: starts decodes and supplies the clock.
pub trait ImageSource {
    /// Begin decoding `path`; the returned generation identifies its reply.
    fn load(&mut self, path: &Path) -> u64;
    /// Transition settings for new views.
    fn motion(&self) -> ImageMotion;
    /// Monotonic nanoseconds.
    fn now(&self) -> u64;
}

/// One decoded view input, in the view's logical coordinates.
#[derive(Clone, Copy)]
pub enum ImageInput {
    Key {
        sym: u32,
        shift: bool,
        ctrl: bool,
    },
    Move(f64, f64),
    Leave,
    /// A scroll frame: the horizontal and vertical axes, and whether Ctrl was held.
    Scroll {
        axes: (AxisFrame, AxisFrame),
        ctrl: bool,
    },
    Press(f64, f64),
    Release(f64, f64),
    /// A touchpad pinch started at a point.
    PinchBegin(f64, f64),
    /// The spread since `PinchBegin`: 1 is unchanged, above 1 zooms in.
    Pinch(f64),
    PinchEnd,
    /// The pinch was cancelled: the zoom returns to where it started.
    PinchCancel,
}

/// A control routed back to the host window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Zoom,
    Open,
    Close,
    Previous,
    Next,
}

struct Frame {
    index: usize,
    image: Picture,
    /// Filtered reductions of the picture, moved out of it so painting can add levels.
    levels: Mutex<Pyramid>,
}

impl Frame {
    fn new(index: usize, mut image: Picture) -> Self {
        let levels = Mutex::new(std::mem::take(&mut image.levels));
        Self {
            index,
            image,
            levels,
        }
    }
}

/// One image sequence and its current view.
pub struct ImageView {
    paths: Vec<PathBuf>,
    selected: usize,
    request: Option<(u64, usize)>,
    base: Option<Frame>,
    motion: Option<Motion>,
    heading: Heading,
    settings: ImageMotion,
    embedded: bool,
    pending: Option<Frame>,
    scroll: swipe::Scroll,
    failed: bool,
    pointer: Option<(i32, i32)>,
    focus: Option<Control>,
    outside_press: Option<(f64, f64)>,
    closing: Option<u64>,
    zoom: Zoom,
    pan: Pan,
    /// The scale a pinch started from, and the zoom to restore if it is cancelled.
    pinch: Option<(f64, Option<zoom::Place>)>,
    last_press: Option<(u64, (f64, f64))>,
    /// Input may have changed the picture on screen since the last [`Self::take_changed`].
    changed: bool,
    /// The output scale of the last paint, in 1/120 units. Zoom works in buffer
    /// pixels, so input converts logical pointer offsets with it.
    output: AtomicU32,
}

impl ImageView {
    pub fn new(paths: Vec<PathBuf>, selected: usize, source: &mut impl ImageSource) -> Self {
        let request = paths
            .get(selected)
            .map(|path| (source.load(path), selected));
        let settings = source.motion();
        Self {
            paths,
            selected,
            request,
            base: None,
            motion: None,
            heading: Heading::Next,
            settings,
            embedded: false,
            pending: None,
            scroll: swipe::Scroll::default(),
            failed: false,
            pointer: None,
            focus: None,
            outside_press: None,
            closing: None,
            zoom: Zoom::new(settings.zoom),
            pan: Pan::default(),
            pinch: None,
            last_press: None,
            changed: false,
            output: AtomicU32::new(Scale::ONE.units()),
        }
    }

    /// A Files preview replaces each picture and its caption together.
    /// Standalone transition settings must not delay an embedded switch.
    pub fn embedded(paths: Vec<PathBuf>, selected: usize, source: &mut impl ImageSource) -> Self {
        let mut view = Self::new(paths, selected, source);
        view.embedded = true;
        view.settings = ImageMotion {
            zoom: view.settings.zoom,
            ..ImageMotion::new(TransitionStyle::None, 0)
        };
        view
    }

    /// Whether input since the last call may have changed what [`Self::paint`] draws.
    /// Loading and running glides have their own reports, [`Self::receive`] and
    /// [`Self::animating`].
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The output scale the view was last drawn at.
    fn output(&self) -> Scale {
        Scale::from_units(self.output.load(Ordering::Relaxed))
    }

    /// Buffer pixels per logical pixel at the last painted scale, exact for 1/120 steps.
    fn factor(&self) -> f64 {
        f64::from(self.output().units()) / f64::from(stilra_scale::UNITS_PER_ONE)
    }

    fn displayed_index(&self) -> usize {
        self.base
            .as_ref()
            .map_or(self.selected, |frame| frame.index)
    }

    fn loading(&self) -> bool {
        self.request.is_some()
    }

    pub fn focus_open(&mut self) {
        self.focus = Some(Control::Open);
    }

    /// Accept the decode reply for `generation`; true when it was the awaited one.
    pub fn receive(&mut self, generation: u64, image: Option<Picture>, now: u64) -> bool {
        let Some((expected, index)) = self.request else {
            return false;
        };

        if generation != expected {
            return false;
        }

        self.request = None;
        self.decoded(index, image, now);

        true
    }

    /// The images one step away, next first, for hosts that decode ahead.
    pub fn adjacent(&self) -> Vec<&Path> {
        [Control::Next, Control::Previous]
            .into_iter()
            .filter_map(|control| self.step_target(control, 1))
            .filter(|&index| index != self.selected)
            .map(|index| self.paths[index].as_path())
            .collect()
    }

    fn step_target(&self, control: Control, steps: usize) -> Option<usize> {
        let count = self.paths.len();

        match control {
            Control::Previous if self.selected > 0 && self.selected < count => {
                Some(self.selected.saturating_sub(steps))
            }
            Control::Next if count > 1 && self.selected < count => {
                let next = (self.selected + steps) % count;
                (next != self.selected).then_some(next)
            }
            _ => None,
        }
    }

    fn select(&mut self, index: usize, heading: Heading, source: &mut impl ImageSource) {
        self.selected = index;
        self.heading = heading;
        self.pending = None;
        self.request = None;
        self.failed = false;
        let base = self.base.as_ref().is_some_and(|frame| frame.index == index);

        if let Some(motion) = &mut self.motion {
            if base || motion.frame.index == index {
                motion.direct(source.now(), !base);
                return;
            }
        } else if base {
            return;
        }

        self.request = Some((source.load(&self.paths[index]), index));
    }

    fn decoded(&mut self, index: usize, image: Option<Picture>, now: u64) {
        let Some(image) = image else {
            if self.embedded {
                self.base = None;
            }
            self.failed = true;
            return;
        };

        let frame = Frame::new(index, image);

        // The opening image enters like any other, over the empty stage.
        if self.settings.style == TransitionStyle::None {
            self.base = Some(frame);
            self.zoom.reset();
        } else if self.motion.is_some() {
            self.pending = Some(frame);
        } else {
            self.begin_motion(frame, now);
        }
    }

    fn begin_motion(&mut self, frame: Frame, now: u64) {
        self.motion = Some(Motion::new(
            frame,
            self.heading,
            now,
            self.settings.duration,
        ));
    }

    /// Begin an embedded dismissal. The host can discard the view immediately
    /// when motion is disabled. Late decodes must not change the departing frame.
    pub fn begin_close(&mut self, now: u64) {
        self.closing.get_or_insert(now);
        self.request = None;
        self.pending = None;
    }

    pub fn closing(&self) -> bool {
        self.closing.is_some()
    }

    fn exit_progress(&self, now: u64) -> f64 {
        let Some(start) = self.closing else {
            return 0.0;
        };

        if self.settings.style == TransitionStyle::None {
            return 1.0;
        }

        let duration = self.settings.duration as f64 * (140.0 / 220.0);

        (now.saturating_sub(start) as f64 / duration).min(1.0)
    }

    pub fn closed(&self, now: u64) -> bool {
        self.exit_progress(now) >= 1.0
    }

    pub fn animating(&self) -> bool {
        self.closing() || self.motion.is_some() || self.zoom.gliding() || self.pan.animating()
    }

    pub fn advance(&mut self, now: u64) {
        self.zoom.advance(now);
        self.pan.tick(&mut self.zoom, now);

        if self
            .motion
            .as_ref()
            .is_some_and(|motion| motion.finished(now))
        {
            let motion = self.motion.take().expect("active motion");

            if motion.forward() {
                self.base = Some(motion.frame);
                self.zoom.reset();
            }

            if let Some(frame) = self.pending.take() {
                self.begin_motion(frame, now);
            }
        }
    }
}
