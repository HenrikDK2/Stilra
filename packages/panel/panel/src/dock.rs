use std::sync::LazyLock;
use stilra_raster::{Canvas, Rect};

// The seven 44 px app symbols from the design mockup, baked at 2x.
static ICONS: LazyLock<stilra_image::Image> = LazyLock::new(|| {
    stilra_image::decode(include_bytes!("../assets/dock.png")).expect("built-in dock art")
});

#[derive(Clone, Copy)]
pub enum AppIcon {
    Terminal,
    Browser,
    Files,
    Editor,
    Chat,
    Music,
    Settings,
    Unknown,
}

impl AppIcon {
    pub fn from_id(id: &str) -> Self {
        match id {
            "foot" => Self::Terminal,
            "firefox" => Self::Browser,
            "nautilus" => Self::Files,
            "editor" => Self::Editor,
            "chat" => Self::Chat,
            "music" => Self::Music,
            "settings" => Self::Settings,
            _ => Self::Unknown,
        }
    }

    /// Draws the built-in symbol; `false` when this app has none.
    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect) -> bool {
        if matches!(self, Self::Unknown) {
            return false;
        }

        let size = ICONS.width;
        let start = self as usize * size * size;
        canvas.blit(&ICONS.pixels[start..], size, size, rect);

        true
    }
}
