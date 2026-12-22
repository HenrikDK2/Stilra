//! Theme icons of the rows in view load before they are first painted, so a row never
//! shows its fallback glyph and then the theme's icon.

use super::Kind;
use crate::{App, Process};
use stilra_app::wl::Scale;

/// Logical side of an application icon, as painted in the Name column.
pub(crate) const SIDE: i32 = 20;

/// The theme name an application row looks its icon up by when it has no desktop ID.
pub(crate) fn themed_name(process: &Process) -> String {
    let name = process.display_name().to_ascii_lowercase();

    match name.as_str() {
        "visual studio code" => "code".into(),
        "files" | "stilra-files" => "system-file-manager".into(),
        "terminal" => "utilities-terminal".into(),
        _ => name,
    }
}

impl App {
    /// Loads the icons of the visible application rows now, for at most the shared
    /// first-frame limit. Cached icons cost one lookup each.
    pub fn preload_icons(&mut self, scale: Scale) {
        let side = scale.physical(SIDE) as u32;
        let names: Vec<(String, Option<&str>)> = self
            .scroll
            .visible()
            .filter_map(|index| {
                let row = self.visible.get(index)?;
                let process = self.snapshot.processes.get(row.index)?;

                (!matches!(row.kind, Kind::Member(_)))
                    .then(|| (themed_name(process), process.desktop_id()))
            })
            .collect();

        self.icons.preload(
            names
                .iter()
                .map(|(themed, id)| (id.unwrap_or(themed.as_str()), side)),
            |_| {},
        );
    }
}
