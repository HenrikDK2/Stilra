use super::*;
use crate::handlers::staged::Update;
use crate::{
    state::Surface,
    trace::{Event, Trace},
};

use std::{fmt, sync::LazyLock};

static SDR: LazyLock<ColorDescription> = LazyLock::new(ColorDescription::default);
static SCRGB: LazyLock<ColorDescription> = LazyLock::new(ColorDescription::scrgb);

/// What a buffer shows without a description: scRGB for half-float RGB, SDR otherwise.
fn undescribed(
    buffer: Option<&wayland_server::protocol::wl_buffer::WlBuffer>,
) -> &'static ColorDescription {
    use wayland_server::Resource;

    let half = buffer
        .and_then(|buffer| buffer.data::<crate::handlers::linux_dmabuf::Image>())
        .is_some_and(|image| image.half_float());

    if half { &SCRGB } else { &SDR }
}
#[derive(Default)]
pub struct SurfaceColor {
    pub(super) managed: bool,
    pub(crate) pending: Update<ColorDescription>,
    pub(crate) cached: Update<ColorDescription>,
    current: Option<ColorDescription>,
}

impl SurfaceColor {
    #[cfg(feature = "unit-tests")]
    pub(crate) fn described_for_test(description: ColorDescription) -> Self {
        Self {
            current: Some(description),
            ..Self::default()
        }
    }
}

pub fn cache(color: &mut Option<Box<SurfaceColor>>) {
    if let Some(c) = color {
        c.cached.cache(&mut c.pending);
    }
}

impl State {
    pub fn surface_color<'a>(&self, surface: &'a Surface) -> &'a ColorDescription {
        surface.current_color()
    }
}

impl Surface {
    pub(crate) fn current_color(&self) -> &ColorDescription {
        self.hints
            .color
            .as_ref()
            .and_then(|c| c.current.as_ref())
            .unwrap_or_else(|| undescribed(self.dma.current.as_ref()))
    }

    pub(crate) fn next_color(&self) -> ColorDescription {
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

    pub fn apply_color(&mut self, trace: &mut Trace) -> bool {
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
                    description::PRIMARIES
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

pub struct ColorChange(u32, Option<manager::Primaries>, Transfer, f32);
impl fmt::Display for ColorChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let p = match self.1 {
            Some(manager::Primaries::Srgb) => "srgb",
            Some(manager::Primaries::Bt2020) => "bt2020",
            Some(manager::Primaries::DisplayP3) => "display-p3",
            _ => "custom",
        };

        let t = match self.2 {
            Transfer::Gamma22 => "gamma22",
            Transfer::Pq => "pq",
            Transfer::Hlg => "hlg",
            Transfer::Srgb => "srgb",
            Transfer::Linear => "ext_linear",
        };

        write!(
            f,
            "color surface={} primaries={p} tf={t} max={}",
            self.0, self.3
        )
    }
}
requests!(
    managed::WpColorManagementSurfaceV1,
    WlSurface,
    |s, obj, req, wl, _init| {
        let Some(c) = s
            .surface_mut(wl)
            .filter(|w| w.obj.is_alive())
            .and_then(|w| w.hints.color.as_mut())
        else {
            if !matches!(req, managed::Request::Destroy) {
                obj.post_error(managed::Error::Inert, "surface destroyed");
            }

            return;
        };

        match req {
            managed::Request::SetImageDescription {
                image_description,
                render_intent,
            } => {
                if render_intent != WEnum::Value(manager::RenderIntent::Perceptual) {
                    obj.post_error(managed::Error::RenderIntent, "unsupported render intent");
                } else if let Some(image) = image_description.data::<Image>() {
                    c.pending = Update::Set(image.color);
                } else {
                    obj.post_error(managed::Error::ImageDescription, "invalid description");
                }
            }
            managed::Request::UnsetImageDescription => c.pending = Update::Clear,
            managed::Request::Destroy => {
                c.managed = false;
                c.pending = Update::Clear;
            }
            _ => {}
        }
    }
);
