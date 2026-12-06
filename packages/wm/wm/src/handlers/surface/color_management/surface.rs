use super::*;
use crate::{
    state::Surface,
    trace::{Event, Trace},
};

use std::{fmt, sync::LazyLock};

static SDR: LazyLock<ColorDescription> = LazyLock::new(ColorDescription::default);
#[derive(Default)]
pub struct SurfaceColor {
    pub(super) managed: bool,
    pub(crate) pending: Option<Option<ColorDescription>>,
    pub(crate) cached: Option<Option<ColorDescription>>,
    current: Option<ColorDescription>,
}

pub fn cache(color: &mut Option<Box<SurfaceColor>>) {
    if let Some(c) = color
        && c.pending.is_some()
    {
        c.cached = c.pending.take();
    }
}

impl State {
    pub fn surface_color<'a>(&self, surface: &'a Surface) -> &'a ColorDescription {
        surface.current_color()
    }
}

impl Surface {
    pub(crate) fn current_color(&self) -> &ColorDescription {
        self.color
            .as_ref()
            .and_then(|c| c.current.as_ref())
            .unwrap_or(&SDR)
    }

    pub(crate) fn next_color(&self) -> ColorDescription {
        if self.xclient.is_some() {
            return *SDR;
        }

        let change = self.color.as_ref().and_then(|color| {
            if self.sub.is_some() {
                color.cached
            } else {
                color.pending
            }
        });

        change.or_else(|| self.dma.queued_color()).map_or_else(
            || *self.current_color(),
            |description| description.unwrap_or(*SDR),
        )
    }

    pub fn apply_color(&mut self, trace: &mut Trace) -> bool {
        let Some(c) = &mut self.color else {
            return false;
        };

        let mut changed = false;

        let change = if self.sub.is_some() {
            c.cached.take()
        } else {
            c.pending.take()
        };

        if let Some(next) = change
            && self.xclient.is_none()
        {
            let old = c.current.unwrap_or(*SDR);
            c.current = next;
            let new = next.unwrap_or(*SDR);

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

        if !c.managed && c.pending.is_none() && c.cached.is_none() && c.current.is_none() {
            self.color = None;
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
            .and_then(|w| w.color.as_mut())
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
                    c.pending = Some(Some(image.color));
                } else {
                    obj.post_error(managed::Error::ImageDescription, "invalid description");
                }
            }
            managed::Request::UnsetImageDescription => c.pending = Some(None),
            managed::Request::Destroy => {
                c.managed = false;
                c.pending = Some(None);
            }
            _ => {}
        }
    }
);
