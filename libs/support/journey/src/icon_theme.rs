//! A fixture `Papirus-Dark` icon theme in the case's data home, so a journey can tell the
//! installed theme's artwork from an app's built-in glyphs by its distinctive colours.

use crate::{files_b::solid_png, panel::xdg};
use std::fmt::Write as _;

/// The theme Stilra apps load when the config names none.
const THEME: &str = "Papirus-Dark";
/// Each context is a freedesktop `Context` and its directory under `24x24`.
const CONTEXTS: [(&str, &str); 3] = [
    ("places", "Places"),
    ("mimetypes", "MimeTypes"),
    ("apps", "Applications"),
];

/// Installs the theme with one solid 24 px icon per `(directory, name, 0xRRGGBB)`, where
/// `directory` is `places`, `mimetypes` or `apps`.
///
/// ```text
/// install_icon_theme(&[("apps", "journey-app", 0xe0206a)]);
/// ```
pub fn install_icon_theme(icons: &[(&str, &str, u32)]) {
    let root = xdg("XDG_DATA_HOME").join("icons").join(THEME);
    let listed: Vec<String> = CONTEXTS
        .iter()
        .map(|(directory, _)| format!("24x24/{directory}"))
        .collect();
    let mut index = format!(
        "[Icon Theme]\nName={THEME}\nDirectories={}\n",
        listed.join(",")
    );

    for ((directory, context), path) in CONTEXTS.iter().zip(&listed) {
        let _ = write!(
            index,
            "\n[{path}]\nSize=24\nContext={context}\nType=Fixed\n"
        );
        std::fs::create_dir_all(root.join(format!("24x24/{directory}")))
            .expect("create the theme directory");
    }

    std::fs::write(root.join("index.theme"), index).expect("write the theme index");

    for &(directory, name, color) in icons {
        let path = root.join(format!("24x24/{directory}/{name}.png"));
        std::fs::write(path, solid_png(color)).expect("write the theme icon");
    }
}
