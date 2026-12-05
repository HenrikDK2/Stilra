//! Scale and cursor hints for X11 toolkits and Xcursor.

use super::*;

const ATOM_RESOURCE_MANAGER: u32 = 23;
const ATOM_STRING: u32 = 31;
const PROPERTY_BYTES: u8 = 8;
const STRUCTURE_NOTIFY: u32 = 1 << 17;
const PROPERTY_CHANGE: u32 = 1 << 22;
const BASE_DPI: u32 = 96;
const DPI_UNITS: u32 = 1024;
const SCALE_ONE: u32 = 120;
const DEFAULT_CURSOR_SIZE: u32 = 24;
const SETTING_INTEGER: u8 = 0;
const SETTING_STRING: u8 = 1;
const LITTLE_ENDIAN: u8 = 0;
const SETTING_COUNT: u32 = 5;
const INTEGER_SETTINGS: [&str; 4] = [
    "Gdk/UnscaledDPI",
    "Gdk/WindowScalingFactor",
    "Gtk/CursorThemeSize",
    "Xft/DPI",
];

pub(super) struct Settings {
    /// Dedicated selection window, or zero after another manager takes over.
    pub(super) owner: u32,
    theme: String,
    cursor_size: u32,
    cursor_scale: crate::scale::Scale,
    units: u32,
    serial: u32,
    integers: [u32; INTEGER_SETTINGS.len()],
    changed: [u32; INTEGER_SETTINGS.len()],
    claimed: bool,
}

impl Settings {
    pub(super) fn new() -> Self {
        let theme = std::env::var("XCURSOR_THEME")
            .ok()
            .filter(|theme| !theme.is_empty())
            .unwrap_or_else(|| "default".to_owned());
        let cursor_size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|size| size.parse::<u32>().ok())
            .unwrap_or(DEFAULT_CURSOR_SIZE)
            .max(1);

        Self {
            owner: 0,
            theme,
            cursor_size,
            cursor_scale: crate::scale::Scale::ONE,
            units: 0,
            serial: 0,
            integers: [0; INTEGER_SETTINGS.len()],
            changed: [0; INTEGER_SETTINGS.len()],
            claimed: false,
        }
    }

    fn encode(&mut self, values: [u32; INTEGER_SETTINGS.len()]) -> Vec<u8> {
        self.serial = self.serial.wrapping_add(1);
        let mut bytes = vec![LITTLE_ENDIAN, 0, 0, 0];
        bytes.extend(self.serial.to_le_bytes());
        bytes.extend(SETTING_COUNT.to_le_bytes());

        for (index, (name, value)) in INTEGER_SETTINGS.into_iter().zip(values).enumerate() {
            if self.integers[index] != value {
                self.integers[index] = value;
                self.changed[index] = self.serial;
            }

            setting_header(&mut bytes, SETTING_INTEGER, name, self.changed[index]);
            bytes.extend(value.to_le_bytes());
        }

        setting_header(&mut bytes, SETTING_STRING, "Gtk/CursorThemeName", 1);
        bytes.extend((self.theme.len() as u32).to_le_bytes());
        padded(&mut bytes, self.theme.as_bytes());

        bytes
    }
}

fn padded(bytes: &mut Vec<u8>, value: &[u8]) {
    bytes.extend(value);
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

fn setting_header(bytes: &mut Vec<u8>, kind: u8, name: &str, serial: u32) {
    bytes.extend([kind, 0]);
    bytes.extend((name.len() as u16).to_le_bytes());
    padded(bytes, name.as_bytes());
    bytes.extend(serial.to_le_bytes());
}

impl Manager {
    pub(super) fn open_settings(&mut self) -> io::Result<()> {
        let owner = self.conn.allocate_id().ok_or(io::ErrorKind::InvalidData)?;
        self.conn.create_window(owner, self.root)?;
        self.conn.select_input(owner, PROPERTY_CHANGE)?;
        self.settings.owner = owner;

        Ok(())
    }

    pub(super) fn publish_settings(&mut self, state: &mut State) -> io::Result<()> {
        let Some(atoms) = &self.atoms else {
            return Ok(());
        };

        let units = if state.xnative {
            state.scale.units_120()
        } else {
            SCALE_ONE
        };

        let settings = &mut self.settings;
        let cursor_scale = state.xscale();

        if settings.cursor_scale != cursor_scale {
            settings.cursor_scale = cursor_scale;
            state.apply_client_cursor();
        }

        if settings.units == units {
            return Ok(());
        }

        let dpi = (BASE_DPI * DPI_UNITS * units + SCALE_ONE / 2) / SCALE_ONE;
        let factor = (units / SCALE_ONE).max(1);
        let cursor_size = ((u64::from(settings.cursor_size) * u64::from(units) + 60) / 120)
            .clamp(1, i32::MAX as u64) as u32;
        let resources = format!(
            "Xft.dpi:\t{}\nXcursor.theme:\t{}\nXcursor.size:\t{cursor_size}\n",
            BASE_DPI * units / SCALE_ONE,
            settings.theme,
        );
        self.conn.change_property(
            self.root,
            ATOM_RESOURCE_MANAGER,
            ATOM_STRING,
            PROPERTY_BYTES,
            resources.as_bytes(),
        )?;

        if settings.owner != 0 {
            self.conn.change_property(
                settings.owner,
                atoms.xsettings,
                atoms.xsettings,
                PROPERTY_BYTES,
                &settings.encode([dpi / factor, factor, cursor_size, dpi]),
            )?;
        }

        settings.units = units;

        Ok(())
    }

    pub(super) fn claim_settings(&mut self, time: u32) -> io::Result<()> {
        if self.settings.claimed {
            return Ok(());
        }

        let atoms = self.atoms.as_ref().unwrap();
        self.conn
            .set_selection_owner(self.settings.owner, atoms.xsettings_selection, time)?;
        let sequence = self.conn.get_selection_owner(atoms.xsettings_selection)?;
        self.replies.insert(sequence, Reply::SettingsOwner(time));
        self.settings.claimed = true;

        Ok(())
    }

    pub(super) fn announce_settings(&mut self, owner: u32, time: u32) -> io::Result<()> {
        if self.settings.owner == 0 || owner != self.settings.owner {
            return self.close_settings();
        }

        let atoms = self.atoms.as_ref().unwrap();
        self.conn.client_message(
            self.root,
            STRUCTURE_NOTIFY,
            self.root,
            atoms.manager,
            [time, atoms.xsettings_selection, owner, 0, 0],
        )?;

        Ok(())
    }

    pub(super) fn close_settings(&mut self) -> io::Result<()> {
        let owner = std::mem::take(&mut self.settings.owner);

        if owner != 0 {
            self.conn.destroy_window(owner)?;
        }

        Ok(())
    }
}
