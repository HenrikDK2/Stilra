//! `wm_share_source_v1` creation: source descriptors and their validation.

use super::protocol::{
    wm_share_source_v1::WmShareSourceV1,
    wm_share_v1::{self as manager, WmShareV1},
};
use crate::handlers::capture::share::session::ShareSessionEnds as _;

use crate::handlers::*;
use wm_capture_model::source::{Part, Pin, ShareSource};
use wm_core::layout::Rect;

/// Largest region coordinate or side accepted; the output clamps it further.
const REGION_LIMIT: i32 = 1 << 20;

/// Largest thumbnail the picker may ask for.
const THUMBNAIL_MAX: (u32, u32) = (320, 200);

pub(super) trait ShareSources {
    /// Create the source a `*_source` request names; other requests come back unhandled.
    fn create_source(
        &mut self,
        bind: &WmShareV1,
        request: manager::Request,
        init: &mut DataInit<'_, State>,
    ) -> Option<manager::Request>;

    /// Pin `rect` to toplevel `handle` at its current offset; an unknown handle resolves as gone.
    fn pin(&self, handle: u32, name: &str, rect: Rect) -> Pin;
}

impl ShareSources for State {
    fn create_source(
        &mut self,
        bind: &WmShareV1,
        request: manager::Request,
        init: &mut DataInit<'_, State>,
    ) -> Option<manager::Request> {
        let state = self;

        match request {
            manager::Request::OutputSource { id, output } => {
                init.init(id, Data(ShareSource::Output { output }));
            }
            manager::Request::ToplevelSource { id, handle } => {
                let generation = state
                    .surfaces
                    .iter()
                    .find(|surface| {
                        surface.id == handle && wm_capture_ops::share::picker::listed(surface)
                    })
                    .map(|surface| surface.map_generation);
                init.init(id, Data(ShareSource::Toplevel { handle, generation }));
            }
            manager::Request::RegionSource {
                id,
                output,
                x,
                y,
                width,
                height,
                pin_toplevel,
            } => {
                if width < 1 || height < 1 {
                    bind.post_error(manager::Error::BadRegion, "empty region");
                    return None;
                }

                // Far beyond any output; keeps rectangle edges free of overflow.
                let rect = Rect::new(
                    x.clamp(-REGION_LIMIT, REGION_LIMIT),
                    y.clamp(-REGION_LIMIT, REGION_LIMIT),
                    width.min(REGION_LIMIT as u32) as i32,
                    height.min(REGION_LIMIT as u32) as i32,
                );
                let pin = (pin_toplevel != 0).then(|| state.pin(pin_toplevel, &output, rect));
                init.init(id, Data(ShareSource::Region { output, rect, pin }));
            }
            manager::Request::UltrawideSource { id, output, part } => {
                let part = match part {
                    WEnum::Value(manager::UltrawidePart::Center) => Part::Center,
                    WEnum::Value(manager::UltrawidePart::Left) => Part::Left,
                    WEnum::Value(manager::UltrawidePart::Right) => Part::Right,
                    _ => {
                        bind.post_error(manager::Error::BadMode, "unknown ultrawide part");
                        return None;
                    }
                };

                init.init(id, Data(ShareSource::Ultrawide { output, part }));
            }
            manager::Request::SwitchableSource { id, initial } => {
                let inner = plain(bind, &initial)?;

                init.init(id, Data(ShareSource::Switchable(Box::new(inner))));
            }
            manager::Request::ThumbnailSource {
                id,
                source,
                max_width,
                max_height,
            } => {
                if max_width == 0
                    || max_height == 0
                    || max_width > THUMBNAIL_MAX.0
                    || max_height > THUMBNAIL_MAX.1
                {
                    bind.post_error(manager::Error::BadThumbnail, "thumbnail size");
                    return None;
                }

                let inner = plain(bind, &source)?;

                init.init(
                    id,
                    Data(ShareSource::Thumbnail {
                        inner: Box::new(inner),
                        max_width,
                        max_height,
                    }),
                );
            }
            manager::Request::StillSource { id, source } => {
                let inner = plain(bind, &source)?;

                init.init(id, Data(ShareSource::Still(Box::new(inner))));
            }
            request => return Some(request),
        }

        None
    }

    fn pin(&self, handle: u32, name: &str, rect: Rect) -> Pin {
        let desktop = self.desktop();
        let top = desktop.toplevel(handle).unwrap_or_default();
        let (x, y) = desktop.output(name).map_or((rect.x, rect.y), |output| {
            (
                output.canvas.x + output.scale.to_physical(rect.x),
                output.canvas.y + output.scale.to_physical(rect.y),
            )
        });

        Pin {
            handle,
            dx: x.saturating_sub(top.x),
            dy: y.saturating_sub(top.y),
        }
    }
}

/// The descriptor of `source` when it may be wrapped; wrapper sources are a protocol error.
fn plain(bind: &WmShareV1, source: &WmShareSourceV1) -> Option<ShareSource> {
    let inner = source.data::<Data<ShareSource>>()?.0.clone();

    if inner.is_wrapper() {
        bind.post_error(manager::Error::BadSource, "wrapper source wraps a wrapper");
        return None;
    }

    Some(inner)
}
