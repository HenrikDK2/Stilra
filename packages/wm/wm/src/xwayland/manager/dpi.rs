//! Text size hint for native-scale X11 clients: `Xft.dpi` in the root
//! `RESOURCE_MANAGER` property, which Xft, Qt and GTK read at startup.

use super::*;

/// Predefined atoms: `RESOURCE_MANAGER` and `STRING`.
const ATOM_RESOURCE_MANAGER: u32 = 23;
const ATOM_STRING: u32 = 31;

/// Dots per inch at output scale 1.
const BASE_DPI: u32 = 96;

impl Manager {
    /// Publishes `Xft.dpi`: 96 times the output scale for native X11
    /// clients, plain 96 when the compositor upscales them. Writes only on change.
    pub(super) fn publish_dpi(&mut self, state: &State) -> io::Result<()> {
        if self.atoms.is_none() {
            return Ok(());
        }

        let dpi = if state.xnative {
            BASE_DPI * state.scale.units_120() / 120
        } else {
            BASE_DPI
        };

        if self.dpi == dpi {
            return Ok(());
        }

        self.dpi = dpi;
        let resources = format!("Xft.dpi:\t{dpi}\n");

        self.conn.change_property(
            self.root,
            ATOM_RESOURCE_MANAGER,
            ATOM_STRING,
            8,
            resources.as_bytes(),
        )?;

        Ok(())
    }
}
