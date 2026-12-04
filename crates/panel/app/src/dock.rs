use shared_raster::{Canvas, Rect};
use std::sync::LazyLock;

// The seven 44 px app symbols from the design mockup, baked at 2x.
static ICONS: LazyLock<shared_image::Image> = LazyLock::new(|| {
    shared_image::decode(include_bytes!("../assets/dock.png")).expect("built-in dock art")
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

    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect) {
        if matches!(self, Self::Unknown) {
            return;
        }

        let size = ICONS.width;
        let start = self as usize * size * size;
        canvas.blit(&ICONS.pixels[start..], size, size, rect);
    }
}
