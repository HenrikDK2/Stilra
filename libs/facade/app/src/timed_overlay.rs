//! Timed indicator cards with a command socket and optional lazy Pulse requests.
use crate::{
    CommandSocket, Size,
    motion::MotionPreference,
    overlay::{Overlay, OverlaySession, Result},
    wl::{
        LayerSurface,
        layer::{Anchor, Layer},
    },
};

use std::{cell::RefCell, ops::ControlFlow, time::Duration};
use stilra_config::Look;
use stilra_sys::time::monotonic_ns;
use stilra_ui::{
    IconKind, Rect, Text,
    widgets::{FeedbackCard, Indicator as IndicatorCard},
};

mod content;
use content::{Content, Revision};

#[cfg(test)]
mod tests;

/// How long a feedback card takes to fade out at motion speed 1.
const FADE_MS: u64 = 220;

/// Content of an indicator card.
///
/// ```
/// # use stilra_app::timed_overlay::Card;
/// struct Label(String);
/// impl Card for Label {
///     fn caption(&self) -> String { self.0.clone() }
/// }
/// ```
pub trait Card {
    fn caption(&self) -> String;
    fn icon(&self) -> Option<IconKind> {
        None
    }

    fn level(&self) -> Option<u16> {
        None
    }

    fn warning(&self) -> bool {
        false
    }
}

#[cfg(feature = "audio")]
mod audio;
#[cfg(feature = "audio")]
pub use audio::Request;

/// One bottom-anchored indicator. The runtime shares one deadline with Wayland.
///
/// ```ignore
/// TimedOverlay::new("osd", Duration::from_secs(2))
///     .run(first, |command| Some(command.reading()))?;
/// ```
pub struct TimedOverlay<'a> {
    name: &'a str,
    duration: Duration,
    margin: i32,
    centered_glyph: bool,
}

impl<'a> TimedOverlay<'a> {
    /// An indicator with the shell's standard 1.5-second visibility timeout.
    pub fn standard(name: &'a str) -> Self {
        Self::new(
            name,
            Duration::from_millis(1500) / stilra_os_api::time::scale(),
        )
    }

    pub fn new(name: &'a str, duration: Duration) -> Self {
        Self {
            name,
            duration,
            margin: 64,
            centered_glyph: false,
        }
    }

    /// Show a large feedback card (glyph over caption) centred on the output, fading out.
    pub fn centered_glyph(mut self) -> Self {
        self.centered_glyph = true;
        self
    }

    pub fn run<C: std::fmt::Display + std::str::FromStr, R: Card>(
        self,
        first: C,
        mut reading: impl FnMut(C) -> Option<R>,
    ) -> Result<()> {
        CommandSocket::serve(&format!("{}.sock", self.name), first, |first, socket| {
            let state;
            let reading = RefCell::new(&mut reading);
            let session = self.open()?;
            state = RefCell::new(Popup::new(self.duration, self.centered_glyph));
            run_commands(
                session,
                first,
                socket,
                |command| {
                    if let Some(card) = reading.borrow_mut()(command) {
                        state.borrow_mut().show(card);
                    }
                },
                |window| state.borrow_mut().update(window, false),
            )
        })
    }

    fn open<'s>(&self) -> Result<OverlaySession<'s>> {
        let ((width, height), anchor, bottom) = if self.centered_glyph {
            (FeedbackCard::SIZE, Anchor::empty(), 0)
        } else {
            (IndicatorCard::SIZE, Anchor::Bottom, self.margin)
        };
        let role = LayerSurface::builder(Layer::Overlay)
            .namespace(self.name)
            .anchor(anchor)
            .size(Size::new(width, height))
            .margin(0, 0, bottom, 0)
            .exclusive_zone(-1)
            .input_passthrough();

        Overlay::open(role, false, None)
    }
}

fn run_commands<'s, C: std::str::FromStr>(
    mut session: OverlaySession<'s>,
    first: C,
    socket: CommandSocket,
    handle: impl Fn(C) + Copy + 's,
    mut update: impl FnMut(&mut Overlay) -> Result<ControlFlow<(), Option<u64>>>,
) -> Result<()> {
    let commands = socket.commands(&mut session.runtime, move |_, command| {
        handle(command);
        Ok(())
    })?;
    handle(first);
    session.run(|window| match update(window)? {
        ControlFlow::Break(()) => commands.command(CommandSocket::retire_if_idle),
        next => Ok(next),
    })
}

struct Popup<R> {
    content: Content<R>,
    look: Look,
    text: Text,
    dirty: bool,
    /// A large glyph card that fades out, instead of the indicator strip.
    centered: bool,
    fade_ns: u64,
}

impl<R: Card> Popup<R> {
    fn new(duration: Duration, centered_glyph: bool) -> Self {
        let look = Look::load();
        let fade_ns = MotionPreference::session().duration_ns(FADE_MS)
            / u64::from(stilra_os_api::time::scale());

        Self {
            content: Content::new(duration),
            text: Text::new(&look.font, &look.mono),
            look,
            dirty: false,
            centered: centered_glyph,
            fade_ns: if centered_glyph {
                fade_duration(duration, fade_ns)
            } else {
                0
            },
        }
    }

    fn show(&mut self, reading: R) {
        let revision = self.request();
        self.complete(revision, reading);
    }

    fn request(&mut self) -> Revision {
        self.content.request()
    }

    fn complete(&mut self, revision: Revision, reading: R) {
        if self.content.complete(revision, reading, monotonic_ns()) {
            crate::profiling::milestone("service:overlay-show", [0; 3]);
            self.dirty = true;
        }
    }

    fn update(&mut self, app: &mut Overlay, pending: bool) -> Result<ControlFlow<(), Option<u64>>> {
        let now = monotonic_ns();
        let ControlFlow::Continue(expired) = self.content.advance(now, pending) else {
            return Ok(ControlFlow::Break(()));
        };

        let Some((reading, deadline)) = &self.content.visible else {
            if expired {
                app.invalidate();
            }

            // Retry the transparent frame when a released buffer becomes available.
            app.draw(|_, _| {})?;
            return Ok(ControlFlow::Continue(None));
        };

        let remaining = deadline.saturating_sub(now);
        let fading = remaining <= self.fade_ns;

        if std::mem::take(&mut self.dirty) || fading {
            app.invalidate();
        }

        let (text, theme) = (&mut self.text, &self.look.theme);
        app.draw(|painter, size| {
            let rect = Rect::new(0, 0, size.width as i32, size.height as i32);

            if self.centered {
                if let Some(icon) = reading.icon() {
                    let opacity = fade_opacity(remaining, self.fade_ns);
                    let caption = reading.caption();
                    FeedbackCard::new(&caption, icon)
                        .warning(reading.warning())
                        .paint(&mut painter.widgets(text, theme), rect, opacity);
                }

                return;
            }

            let caption = reading.caption();
            let mut card = IndicatorCard::new(&caption);

            if let Some(icon) = reading.icon() {
                card = card.icon(icon);
            }

            if let Some(level) = reading.level() {
                card = card.level(level);
            }

            card.paint(&mut painter.widgets(text, theme), rect, 0);
        })?;

        let next = if fading {
            monotonic_ns().saturating_add(16_666_667).min(*deadline)
        } else {
            *deadline - self.fade_ns
        };

        Ok(ControlFlow::Continue(Some(next)))
    }
}

#[test]
fn short_lived_fade_starts_opaque() {
    for speed in [0, 1, 10] {
        let fade = fade_duration(Duration::from_millis(50), speed * 150_000_000);
        assert!(fade <= 50_000_000);
        assert_eq!(fade_opacity(50_000_000, fade), 1.0);
        if speed != 0 {
            assert_eq!(fade_opacity(0, fade), 0.0);
        }
    }
}

fn fade_duration(lifetime: Duration, requested: u64) -> u64 {
    requested.min(u64::try_from(lifetime.as_nanos()).unwrap_or(u64::MAX))
}

fn fade_opacity(remaining: u64, fade: u64) -> f32 {
    if remaining >= fade {
        return 1.0;
    }

    let progress = remaining as f32 / fade as f32;
    progress * progress * (3.0 - 2.0 * progress)
}
