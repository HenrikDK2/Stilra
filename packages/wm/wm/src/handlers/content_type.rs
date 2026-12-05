//! `wp_content_type_v1`: what a surface shows (photo, video, game).
//!
//! The hint follows the buffer's commit boundaries. A `game` surface may
//! present with async flips without a tearing-control object
//! (`State::prepare_present`), and a `photo` or `video` surface does not turn
//! on adaptive sync (`backend/kms/draw.rs`).
use super::*;
use wayland_protocols::wp::content_type::v1::server::{
    wp_content_type_manager_v1 as manager, wp_content_type_v1 as content,
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Kind {
    #[default]
    None,
    Photo,
    Video,
    Game,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Photo => "photo",
            Self::Video => "video",
            Self::Game => "game",
        }
    }
}

impl From<content::Type> for Kind {
    fn from(kind: content::Type) -> Self {
        match kind {
            content::Type::Photo => Self::Photo,
            content::Type::Video => Self::Video,
            content::Type::Game => Self::Game,
            _ => Self::None,
        }
    }
}

impl State {
    /// Kind of content the surface with this window id declared.
    pub(crate) fn content_kind(&self, id: u32) -> Kind {
        self.surfaces
            .iter()
            .find(|surface| surface.id == id)
            .map_or(Kind::None, |surface| surface.content_type.current())
    }

    /// Whether adaptive sync suits the surface: still images and fixed-rate
    /// video gain nothing from it.
    pub(crate) fn allows_adaptive_sync(&self, id: u32) -> bool {
        !matches!(self.content_kind(id), Kind::Photo | Kind::Video)
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpContentTypeManagerV1, _>(1, ());
}

global!(manager::WpContentTypeManagerV1);

requests!(
    manager::WpContentTypeManagerV1,
    (),
    |state, object, req, _data, init| {
        if let manager::Request::GetSurfaceContentType { id, surface } = req {
            init.init(id, surface.clone());

            if let Some(surface) = state.surface_mut(&surface)
                && !surface.content_type.claim()
            {
                object.post_error(
                    manager::Error::AlreadyConstructed,
                    "surface already has a content type object",
                );
            }
        }
    }
);

requests!(
    content::WpContentTypeV1,
    wl_surface::WlSurface,
    |state, _object, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource) else {
            return;
        };

        match req {
            content::Request::SetContentType {
                content_type: WEnum::Value(kind),
            } => surface.content_type.pending = Some(kind.into()),
            content::Request::Destroy => surface.content_type.release(Kind::None),
            _ => {}
        }
    }
);
