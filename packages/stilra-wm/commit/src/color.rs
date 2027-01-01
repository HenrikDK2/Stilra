//! `wp_color_management_v1` state of a surface: the description its buffers are in.

use std::sync::LazyLock;
use stilra_color::{ColorDescription, Primaries};
use wayland_protocols::wp::color_management::v1::server::wp_color_manager_v1::Primaries as P;
use wm_buffer::staged::Update;
use wm_state::{State, Surface};
pub use wm_trace_model::ColorChange;
use wm_trace_model::{Event, Trace};

/// The named primaries offered to clients.
pub const PRIMARIES: &[(P, Primaries)] = &[
    (P::Srgb, Primaries::Srgb),
    (P::Bt2020, Primaries::Bt2020),
    (P::DisplayP3, Primaries::DisplayP3),
];

static SDR: LazyLock<ColorDescription> = LazyLock::new(ColorDescription::default);

static SCRGB: LazyLock<ColorDescription> = LazyLock::new(ColorDescription::scrgb);

/// What a buffer shows without a description: scRGB for half-float RGB, SDR otherwise.
fn undescribed(
    buffer: Option<&wayland_server::protocol::wl_buffer::WlBuffer>,
) -> &'static ColorDescription {
    use wayland_server::Resource;

    let half = buffer
        .and_then(|buffer| buffer.data::<wm_buffer::dmabuf::Image>())
        .is_some_and(|image| image.half_float());

    if half { &SCRGB } else { &SDR }
}

#[cfg(feature = "unit-tests")]
pub use wm_commit_model::content_hints::SurfaceColor;
pub use wm_commit_model::content_hints::cache;

/// `State` operations of this module.
pub trait ColorStateOps {
    fn surface_color<'a>(&self, surface: &'a Surface) -> &'a ColorDescription;
}

impl ColorStateOps for State {
    #[inline]
    fn surface_color<'a>(&self, surface: &'a Surface) -> &'a ColorDescription {
        surface.current_color()
    }
}

/// `Surface` operations of this module.
pub trait ColorSurfaceOps {
    fn current_color(&self) -> &ColorDescription;

    fn next_color(&self) -> ColorDescription;

    fn apply_color(&mut self, trace: &mut Trace) -> bool;
}

impl ColorSurfaceOps for Surface {
    fn current_color(&self) -> &ColorDescription {
        self.hints
            .color
            .as_ref()
            .and_then(|c| c.current.as_ref())
            .unwrap_or_else(|| undescribed(self.dma.current.as_ref()))
    }

    fn next_color(&self) -> ColorDescription {
        if self.x.client.is_some() {
            return *SDR;
        }

        let change = self
            .hints
            .color
            .as_ref()
            .map(|color| {
                if self.sub.is_some() {
                    color.cached
                } else {
                    color.pending
                }
            })
            .filter(|change| !change.is_preserved())
            .or_else(|| self.dma.queued_color())
            .unwrap_or_default();

        match change {
            Update::Preserve => *self.current_color(),
            Update::Clear => {
                *undescribed(self.staged.buffer.as_set().or(self.dma.current.as_ref()))
            }
            Update::Set(description) => description,
        }
    }

    fn apply_color(&mut self, trace: &mut Trace) -> bool {
        let Some(c) = &mut self.hints.color else {
            return false;
        };

        let mut changed = false;

        let change = if self.sub.is_some() {
            std::mem::take(&mut c.cached)
        } else {
            std::mem::take(&mut c.pending)
        };

        if !change.is_preserved() && self.x.client.is_none() {
            let old = c.current.unwrap_or(*SDR);
            change.apply(&mut c.current);
            let new = c.current.unwrap_or(*SDR);

            if old != new {
                changed = true;
                trace.push(Event::Color(ColorChange(
                    self.id,
                    PRIMARIES
                        .iter()
                        .find(|(_, p)| *p == new.primaries)
                        .map(|(p, _)| *p),
                    new.transfer,
                    new.luminance.max,
                )));
            }
        }

        if !c.managed && c.pending.is_preserved() && c.cached.is_preserved() && c.current.is_none()
        {
            self.hints.color = None;
        }

        changed
    }
}
