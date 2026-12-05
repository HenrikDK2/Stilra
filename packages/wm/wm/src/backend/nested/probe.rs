//! Startup look at the host before configuration loads: whether it can pass every
//! shortcut through (decides `Mod`) and how large its output is (default window size).

use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_output, wl_registry},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const INHIBIT_INTERFACE: &str = "zwp_keyboard_shortcuts_inhibit_manager_v1";

/// Window size when the host reports no output mode.
const FALLBACK_SIZE: (i32, i32) = (1600, 900);

/// Share of the host output's logical size the window takes, in percent.
const WINDOW_PERCENT: i32 = 80;

/// Smallest and largest window side the compositor accepts (`--size`).
const SIDE_RANGE: std::ops::RangeInclusive<i32> = 5..=8192;

/// What the nested backend needs to know about the host before it starts.
pub struct Host {
    /// The host has `zwp_keyboard_shortcuts_inhibit_manager_v1`.
    pub inhibit: bool,
    /// Logical size of the host's first output, if it reported a current mode.
    output: Option<(i32, i32)>,
}

struct Output {
    mode: Option<(i32, i32)>,
    scale: i32,
}

impl Host {
    /// Connects to the host once and reads its globals and first output.
    pub fn probe() -> Result<Self> {
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<Output>(&connection)?;
        let inhibit = globals
            .contents()
            .with_list(|list| list.iter().any(|g| g.interface == INHIBIT_INTERFACE));
        let mut output = Output {
            mode: None,
            scale: 1,
        };

        if let Ok(object) = globals.bind::<wl_output::WlOutput, _, _>(&queue.handle(), 1..=2, ()) {
            queue.roundtrip(&mut output)?;
            drop(object);
        }

        let scale = output.scale.max(1);

        Ok(Self {
            inhibit,
            output: output.mode.map(|(w, h)| (w / scale, h / scale)),
        })
    }

    /// Probes the host and returns the session `Mod` and window size; an explicit
    /// `--size` wins over the host-derived default.
    pub fn startup(modifier: u32, size: (i32, i32), size_given: bool) -> Result<(u32, (i32, i32))> {
        let host = Self::probe()?;
        let size = if size_given { size } else { host.window_size() };

        Ok((host.modifier(modifier), size))
    }

    /// `Mod` for the session: Super stays only when the host passes it through.
    pub fn modifier(&self, requested: u32) -> u32 {
        if self.inhibit || requested != wm_core::keymap::SUPER {
            return requested;
        }

        stilra_log::warn!(
            "app",
            "wm: host lacks keyboard shortcut inhibit; Mod is Alt"
        );

        wm_core::keymap::ALT
    }

    /// Default window size: 80% of the host output, else 1600x900.
    pub fn window_size(&self) -> (i32, i32) {
        let Some((w, h)) = self.output else {
            return FALLBACK_SIZE;
        };

        let side = |length: i32| {
            (length * WINDOW_PERCENT / 100).clamp(*SIDE_RANGE.start(), *SIDE_RANGE.end())
        };

        (side(w), side(h))
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Output {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Output {
    fn event(
        output: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => output.mode = Some((width, height)),
            wl_output::Event::Scale { factor } => output.scale = factor,
            _ => {}
        }
    }
}
