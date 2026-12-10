//! The `theme { }` config block: reads [`Theme`] tokens from config text and files.

use crate::block_settings;
pub use stilra_color::Theme;

/// Loads appearance from an explicit config or the standard Stilra config.
///
/// ```
/// let theme = stilra_config::theme::load(None);
/// let dark = theme.prefers_dark();
/// ```
pub fn load(path: Option<&std::path::Path>) -> Theme {
    let path = path
        .map(std::path::Path::to_path_buf)
        .or_else(crate::default_path);

    match path.and_then(|path| crate::read_to_string(&path).ok()) {
        Some(source) => parse(&source, "stilra"),
        None => Theme::default(),
    }
}

/// Reads only the appearance tokens from the system config for the login screen.
pub fn for_greeter() -> Theme {
    let path = "/etc/stilra/config";
    stilra_log::info!("config", path = path, "greeter theme configuration");

    match std::fs::read_to_string(path) {
        Ok(source) => parse(&source, "greeter"),
        Err(_) => Theme::default(),
    }
}

/// Reads the tokens in the shared config, reporting unknown keys and invalid colors.
///
/// ```text
/// let theme = stilra_config::theme::parse("theme {\n accent = #3584e4\n}\n", "example");
/// assert_eq!(theme.accent, theme.active);
///
/// // The tile drop zone defaults to the panel glass, follows a glass override,
/// // and takes its own override.
/// let theme = stilra_config::Theme::default();
/// assert_eq!(theme.tile_preview, theme.glass);
/// let theme = stilra_config::theme::parse("theme {\n glass = #102030c0\n}\n", "example");
/// assert_eq!(theme.tile_preview, theme.glass);
/// let source = "theme {\n tile-preview = #11223344\n}\n";
/// let theme = stilra_config::theme::parse(source, "example");
/// assert_eq!(theme.tile_preview.alpha, 0x44);
/// assert_ne!(theme.tile_preview, theme.glass);
/// ```
pub fn parse(source: &str, component: &str) -> Theme {
    let mut theme = Theme::default();
    theme.apply(block_settings(source, "theme"), |key, value| {
        stilra_log::warn!(
            "config",
            "{component}: invalid setting {key} = {value} in theme"
        );
    });

    theme
}
