use super::*;
use wayland_server::WEnum;
use wm_buffer::staged::Update;

requests!(
    managed::WpColorManagementSurfaceV1,
    Data<WlSurface>,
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
