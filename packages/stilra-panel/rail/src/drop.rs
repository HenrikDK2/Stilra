//! Dock drag-and-drop preview and item types shared with rail painting and screen layout.

use stilra_desktop_entries::DroppedApp;
use stilra_icons_pixels::PixelIcon;
use stilra_ui::{Rect, widgets::InsertGap};

pub const URI_LIST: &str = "text/uri-list";
pub const DOCK_TILE: &str = "application/x-stilra-dock-tile";

#[derive(Clone)]
pub struct Artwork {
    pub icon: String,
    pub pixels: Option<PixelIcon>,
    pub show_add_badge: bool,
}

#[derive(Default)]
pub struct Preview {
    pub gap: InsertGap,
    pub art: Option<Artwork>,
    pub ghost: Option<Rect>,
    pub animate: bool,
}

pub enum Item {
    Tile(String),
    File(DroppedApp, Artwork),
}

impl Item {
    #[inline]
    pub fn key(&self) -> &str {
        match self {
            Self::Tile(key) => key,
            Self::File(app, _) => &app.id,
        }
    }

    #[inline]
    pub fn mime(&self) -> &'static str {
        match self {
            Self::Tile(_) => DOCK_TILE,
            Self::File(..) => URI_LIST,
        }
    }

    pub fn art(&self) -> Artwork {
        match self {
            Self::Tile(icon) => Artwork {
                icon: icon.clone(),
                pixels: None,
                show_add_badge: false,
            },
            Self::File(_, artwork) => artwork.clone(),
        }
    }
}
