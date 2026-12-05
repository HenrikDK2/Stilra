//! Pointing devices: decoders and per-device settings. Their events reach
//! `State` through `apply`; `source` feeds fake devices to flows.

mod apply;
pub(crate) mod source;
pub(crate) mod touch;

use stilra_input::{
    Event, Mouse, Raw, Settings, Touchpad, Touchscreen, codes::*, touchscreen::Range,
};

use stilra_input::tablet::{PAD_BUTTON_COUNT, PAD_BUTTON_FIRST, Tablet, TabletAxes};
use wm_core::config::{InputRule, input_output, key_repeat, resolve_input};

/// Touchpad axis ranges, from the device or a flow.
#[derive(Clone, Copy)]
pub(crate) struct PadGeometry {
    pub width: i32,
    pub units_per_mm_x: i32,
    pub units_per_mm_y: i32,
}

/// What kind of device to decode.
#[derive(Clone, Copy)]
pub(crate) enum Spec {
    Touchpad(PadGeometry),
    Touchscreen {
        x: Range,
        y: Range,
        single: bool,
    },
    Mouse,
    Tablet(TabletAxes),
    TabletPad(u16),
    /// Fake keyboard; real keyboards have a dedicated backend path.
    Keyboard,
}

enum Decoder {
    Touchpad(Box<Touchpad>),
    Touchscreen(Box<Touchscreen>),
    Tablet(Tablet),
    TabletPad(u16),
    Mouse(Mouse),
    Keyboard,
}

struct Device {
    name: String,
    decoder: Decoder,
    settings: Settings,
    output: Option<String>,
    /// Bit `code - BTN_LEFT` for each button held.
    pressed: u8,
}

impl Device {
    fn new(name: &str, spec: Spec, rules: &[InputRule]) -> Self {
        let (decoder, base) = match spec {
            Spec::Touchpad(pad) => (
                Decoder::Touchpad(Box::new(Touchpad::new(
                    Settings::default(),
                    pad.width,
                    pad.units_per_mm_x,
                    pad.units_per_mm_y,
                ))),
                Settings::default(),
            ),
            Spec::Touchscreen { x, y, single } => {
                let decoder = if single {
                    Touchscreen::single_touch(x, y)
                } else {
                    Touchscreen::new(x, y)
                };

                (Decoder::Touchscreen(Box::new(decoder)), Settings::default())
            }
            Spec::Mouse => (
                Decoder::Mouse(Mouse::new(Settings::mouse())),
                Settings::mouse(),
            ),
            Spec::Tablet(axes) => (Decoder::Tablet(Tablet::new(axes)), Settings::default()),
            Spec::TabletPad(mask) => (Decoder::TabletPad(mask), Settings::default()),
            Spec::Keyboard => (Decoder::Keyboard, Settings::default()),
        };

        let mut device = Self {
            name: name.to_ascii_lowercase(),
            decoder,
            settings: base,
            output: None,
            pressed: 0,
        };

        device.configure(rules, base);

        device
    }

    fn configure(&mut self, rules: &[InputRule], base: Settings) {
        self.settings = resolve_input(rules, &self.name, base);
        self.output = input_output(rules, &self.name);

        match &mut self.decoder {
            Decoder::Touchpad(pad) => pad.configure(self.settings),
            Decoder::Mouse(mouse) => mouse.configure(self.settings),
            Decoder::Keyboard
            | Decoder::Touchscreen(_)
            | Decoder::Tablet(_)
            | Decoder::TabletPad(_) => {}
        }
    }
}

/// Every device wm reads, by stable id.
#[derive(Default)]
pub(crate) struct Devices {
    list: Vec<Option<Device>>,
    rules: Vec<InputRule>,
    /// Seat key repeat: keys per second and delay in milliseconds.
    pub repeat: Option<(u32, u32)>,
}

impl Devices {
    pub fn add(&mut self, name: &str, spec: Spec) -> usize {
        let device = Some(Device::new(name, spec, &self.rules));

        match self.list.iter().position(Option::is_none) {
            Some(id) => {
                self.list[id] = device;
                id
            }
            None => {
                self.list.push(device);
                self.list.len() - 1
            }
        }
    }

    /// Forgets device `id` and returns the buttons it still held.
    pub fn remove(&mut self, id: usize) -> Vec<u16> {
        let held = self.list.get_mut(id).and_then(Option::take);

        (0..8)
            .filter(|bit| held.as_ref().is_some_and(|d| d.pressed & (1 << bit) != 0))
            .map(|bit| BTN_LEFT + bit)
            .collect()
    }

    /// Applies `input` blocks to every device, now and as devices appear.
    pub fn configure(&mut self, rules: Vec<InputRule>) {
        self.repeat = Some(key_repeat(&rules));

        for device in self.list.iter_mut().flatten() {
            let base = match device.decoder {
                Decoder::Mouse(_) => Settings::mouse(),
                _ => Settings::default(),
            };

            device.configure(&rules, base);
        }

        self.rules = rules;
    }

    pub fn repeat(&self) -> (u32, u32) {
        self.repeat.unwrap_or(wm_core::config::DEFAULT_REPEAT)
    }

    /// A key was pressed at `time_us`: touchpads ignore new touches for a moment.
    pub fn typing(&mut self, time_us: u64) {
        for device in self.list.iter_mut().flatten() {
            if let Decoder::Touchpad(pad) = &mut device.decoder {
                pad.typing(time_us);
            }
        }
    }

    /// Decodes one record of device `id`; `out` receives what it produced.
    pub fn feed(&mut self, id: usize, raw: Raw, out: &mut impl FnMut(Event, Option<&str>)) {
        let Some(Some(device)) = self.list.get_mut(id) else {
            return;
        };

        let left_handed = device.settings.left_handed;
        let pressed = &mut device.pressed;
        let mut report = |event: Event| match event {
            Event::Button { code, down } => {
                let code = handed(left_handed, code);
                let bit = code.wrapping_sub(BTN_LEFT);

                if bit < 8 {
                    *pressed = (*pressed & !(1 << bit)) | (u8::from(down) << bit);
                }

                out(Event::Button { code, down }, None);
            }
            other => out(other, device.output.as_deref()),
        };

        match &mut device.decoder {
            Decoder::Touchpad(pad) => pad.event(raw, &mut report),
            Decoder::Touchscreen(screen) => screen.event(raw, &mut report),
            Decoder::Tablet(tablet) => {
                if let Some(frame) = tablet.event(raw) {
                    report(Event::Tablet(frame));
                }
            }
            Decoder::TabletPad(mask) => {
                if let Some(event) = pad_button(*mask, raw) {
                    report(event);
                }
            }
            Decoder::Mouse(mouse) => mouse.event(raw, &mut report),
            Decoder::Keyboard if raw.kind == EV_KEY && (0..=1).contains(&raw.value) => {
                let down = raw.value == 1;

                if down {
                    self.typing(raw.time_us);
                }

                out(
                    Event::Key {
                        code: raw.code,
                        down,
                    },
                    None,
                );
            }
            Decoder::Keyboard => {}
        }
    }
}

fn pad_button(mask: u16, raw: Raw) -> Option<Event> {
    let index = raw.code.wrapping_sub(PAD_BUTTON_FIRST);

    if raw.kind != EV_KEY || index >= PAD_BUTTON_COUNT || !(0..=1).contains(&raw.value) {
        return None;
    }

    let bit = 1 << index;

    (mask & bit != 0).then_some(Event::TabletPadButton {
        button: (mask & (bit - 1)).count_ones(),
        down: raw.value == 1,
    })
}

/// Swaps primary and secondary buttons for left-handed devices.
fn handed(left_handed: bool, code: u16) -> u16 {
    match (left_handed, code) {
        (true, BTN_LEFT) => BTN_RIGHT,
        (true, BTN_RIGHT) => BTN_LEFT,
        _ => code,
    }
}
