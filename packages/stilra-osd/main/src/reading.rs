//! What the indicator popup shows.

use stilra_ui::IconKind;

/// One indicator state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    /// Output volume in percent (0 to 100) and whether the sink is muted.
    Volume {
        percent: u16,
        muted: bool,
    },
    Microphone {
        muted: bool,
    },
    /// Backlight level in percent.
    Brightness {
        percent: u16,
    },
    Caps {
        on: bool,
    },
    Layout(String),
}

impl stilra_app::timed_overlay::Card for Reading {
    fn warning(&self) -> bool {
        matches!(self, Self::Microphone { muted: true })
    }

    fn icon(&self) -> Option<IconKind> {
        let icon = match self {
            Self::Volume { percent, muted } => IconKind::volume(*percent, *muted),
            Self::Microphone { muted: true } => IconKind::MicrophoneOff,
            Self::Microphone { muted: false } => IconKind::Microphone,
            Self::Brightness { .. } => IconKind::Brightness,
            Self::Caps { .. } => IconKind::Lock,
            Self::Layout(_) => return None,
        };

        Some(icon)
    }

    /// Level bar fill, for readings that have a level.
    fn level(&self) -> Option<u16> {
        match self {
            Self::Volume { percent, muted } => Some(if *muted { 0 } else { *percent }),
            Self::Brightness { percent } => Some(*percent),
            _ => None,
        }
    }

    /// Text beside the icon.
    fn caption(&self) -> String {
        match self {
            Self::Volume { muted: true, .. } => "Muted".into(),
            Self::Volume { percent, .. } | Self::Brightness { percent } => format!("{percent}%"),
            Self::Microphone { muted: true } => "Microphone muted".into(),
            Self::Microphone { muted: false } => "Microphone on".into(),
            Self::Caps { on: true } => "Caps Lock on".into(),
            Self::Caps { on: false } => "Caps Lock off".into(),
            Self::Layout(name) => name.clone(),
        }
    }
}

/// Caps Lock LED directories, replaceable only in test builds via `OSD_LED_ROOT`.
const DEFAULT_LED_ROOT: &str = "/sys/class/leds";

fn led_root() -> String {
    led_root_or(stilra_sys::test_string!("OSD_LED_ROOT"))
}

fn led_root_or(override_value: Option<String>) -> String {
    override_value.unwrap_or_else(|| DEFAULT_LED_ROOT.into())
}

/// Caps Lock state from the keyboard LED, off when none exists.
pub fn caps_led() -> bool {
    let root = led_root();

    caps_led_in(std::path::Path::new(&root))
}

/// Reads `brightness` only for `::capslock` LEDs; other LEDs cannot change the answer.
fn caps_led_in(root: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };

    entries.flatten().any(|entry| {
        entry.file_name().to_string_lossy().ends_with("::capslock")
            && std::fs::read_to_string(entry.path().join("brightness"))
                .is_ok_and(|value| value.trim() != "0")
    })
}

#[test]
fn caps_led_reads_only_capslock_leds() {
    let root = std::env::temp_dir().join(format!("osd-leds-{}", std::process::id()));
    let led = |name: &str, value: &str| {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("brightness"), value).unwrap();
    };

    assert!(!caps_led_in(&root));
    led("input0::numlock", "1\n");
    led("input0::capslock", "0\n");
    assert!(!caps_led_in(&root));
    led("input1::capslock", "1\n");
    assert!(caps_led_in(&root));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn osd_led_root_uses_default_without_override() {
    assert_eq!(led_root_or(None), DEFAULT_LED_ROOT);
    assert_eq!(
        led_root_or(Some("/tmp/fake-osd-leds".into())),
        "/tmp/fake-osd-leds"
    );
    if !stilra_sys::test_switch::ENABLED {
        assert_eq!(led_root(), DEFAULT_LED_ROOT);
    }
}

#[test]
fn the_volume_icon_matches_the_panel_at_every_level() {
    let icon =
        |percent, muted| stilra_app::timed_overlay::Card::icon(&Reading::Volume { percent, muted });

    // The panel shows its own glyph beside this one while the level changes.
    assert_eq!(icon(0, false), Some(IconKind::VolumeMute));
    assert_eq!(icon(40, false), Some(IconKind::VolumeLow));
    assert_eq!(icon(50, false), Some(IconKind::VolumeHigh));
    assert_eq!(icon(80, true), Some(IconKind::VolumeMute));
}
