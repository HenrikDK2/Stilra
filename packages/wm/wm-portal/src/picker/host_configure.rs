//! Picker surface lookup and configure handling.
use super::{
    color_ui::ColorUi,
    host::Host,
    region_ui::RegionUi,
    surface::{Kind, Surface},
};

use stilra_wlclient::{Scale, Size};
use wayland_client::protocol::wl_surface::WlSurface;

impl Host {
    fn surface_mut(&mut self, kind: Kind) -> Option<&mut Surface> {
        match kind {
            Kind::Picker => self
                .active
                .as_mut()
                .and_then(|active| active.surface.as_mut()),
            Kind::Region => self
                .active
                .as_mut()
                .and_then(|active| active.region_surface.as_mut()),
            Kind::Color => self
                .active
                .as_mut()
                .and_then(|active| active.color_surface.as_mut()),
            Kind::Consent => self.consent.as_mut().map(|consent| &mut consent.surface),
            Kind::Bind => self.bind.as_mut().map(|bind| &mut bind.surface),
            Kind::Access => self.access.as_mut().map(|dialog| &mut dialog.surface),
        }
    }

    pub(super) fn buffer_scale(&mut self, kind: Kind, proxy: &WlSurface, factor: i32) -> bool {
        self.surface_mut(kind)
            .filter(|surface| surface.surface() == proxy)
            .is_some_and(|surface| {
                let before = surface.scale();
                surface.set_fallback(Scale::from_integer(factor.max(1)));
                surface.scale() != before
            })
    }

    pub(super) fn configure(&mut self, kind: Kind, size: Size) {
        let Some(surface) = self.surface_mut(kind) else {
            return;
        };

        surface.configure(size);

        let (width, height) = (size.width as i32, size.height as i32);

        match kind {
            Kind::Picker => {
                self.preselect();
            }
            Kind::Consent | Kind::Access => {}
            Kind::Bind => {
                if let Some(bind) = &mut self.bind {
                    bind.ui.resize(height);
                }
            }
            Kind::Color => {
                if let Some(active) = &mut self.active {
                    active
                        .color
                        .get_or_insert_with(|| ColorUi::new(width, height));
                }
            }
            Kind::Region => {
                let (Some(active), Some(link)) = (&mut self.active, &self.link) else {
                    return;
                };

                active.region.get_or_insert_with(|| {
                    let name = active
                        .region_output
                        .as_deref()
                        .or_else(|| link.state.output_of(Kind::Picker))
                        .unwrap_or_default();
                    let last = link
                        .state
                        .feed
                        .catalog
                        .last_region
                        .as_ref()
                        .filter(|last| last.output == name)
                        .map(|last| {
                            stilra_ui::Rect::new(
                                last.x,
                                last.y,
                                last.width as i32,
                                last.height as i32,
                            )
                        });

                    RegionUi::new(name.to_owned(), width, height, !active.region_only, last)
                });
            }
        }
    }
}
