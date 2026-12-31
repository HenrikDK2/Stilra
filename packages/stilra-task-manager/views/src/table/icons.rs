//! Theme icons of the rows in view load before they are first painted, so a row never
//! shows its fallback glyph and then the theme's icon.

use super::Kind;
use crate::{App, Process};
use stilra_app::wl::Scale;

/// Logical side of an application icon, as painted in the Name column.
pub const SIDE: i32 = 20;

/// Writes the theme icon name into `buf` with zero heap allocations.
pub fn themed_name_into<'a>(
    process: &Process,
    buf: &'a mut crate::format::StackBuf<128>,
) -> &'a str {
    buf.clear();
    let display = process.display_name();
    if display.eq_ignore_ascii_case("visual studio code") {
        return "code";
    }
    if display.eq_ignore_ascii_case("files") || display.eq_ignore_ascii_case("stilra-files") {
        return "system-file-manager";
    }
    if display.eq_ignore_ascii_case("terminal") {
        return "utilities-terminal";
    }

    if !display.bytes().any(|b| b.is_ascii_uppercase()) {
        buf.push_str(display);
        return buf.as_str();
    }

    for ch in display.chars() {
        let lower = ch.to_ascii_lowercase();
        let mut tmp = [0u8; 4];
        buf.push_str(lower.encode_utf8(&mut tmp));
    }
    buf.as_str()
}

/// The theme name an application row looks its icon up by when it has no desktop ID.
pub fn themed_name(process: &Process) -> String {
    let mut buf = crate::format::StackBuf::<128>::new();
    themed_name_into(process, &mut buf).to_owned()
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
