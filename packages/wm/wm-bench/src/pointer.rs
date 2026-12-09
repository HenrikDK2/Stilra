//! Virtual pointer injection: one command per argument line or per stdin line.
use super::*;
use wayland_client::protocol::wl_pointer::{Axis, AxisSource, ButtonState};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

delegate_noop!(State: ignore ZwlrVirtualPointerManagerV1);
delegate_noop!(State: ignore ZwlrVirtualPointerV1);

const COMMAND_USAGE: &str = concat!(
    "pointer move X Y | button left|middle|right|CODE down|up | drag left|right X Y",
    " | scroll DY | scroll up|down [NOTCHES] | pan DY | pan-end | sleep MS",
    " | key CODE down|up | modifiers MASK",
    "; a leading @MS stamps the event with that protocol time",
);

const BTN_LEFT: u32 = 272;
const BTN_RIGHT: u32 = 273;
const BTN_MIDDLE: u32 = 274;

/// Scroll distance of one wheel notch, in the pointer's axis units.
const NOTCH_UNITS: f64 = 15.0;

/// Super modifier mask held while a `drag` presses its button.
const MASK_SUPER: u32 = 64;

/// Extent of the absolute pointer coordinate space.
#[derive(Clone, Copy)]
struct Extent {
    width: u32,
    height: u32,
}

/// Parse `WIDTHxHEIGHT` from `WM_BENCH_SIZE` (default `DEFAULT_SIZE`).
fn pointer_extent() -> Result<Extent> {
    let size = env::var("WM_BENCH_SIZE").unwrap_or_else(|_| DEFAULT_SIZE.into());
    let (width, height) = size.split_once('x').ok_or("expected WxH")?;

    Ok(Extent {
        width: width.parse()?,
        height: height.parse()?,
    })
}

fn button_code(name: &str) -> Result<u32> {
    match name {
        "left" => Ok(BTN_LEFT),
        "right" => Ok(BTN_RIGHT),
        "middle" => Ok(BTN_MIDDLE),
        code => Ok(code.parse()?),
    }
}

fn button_state(edge: &str) -> Result<ButtonState> {
    match edge {
        "down" => Ok(ButtonState::Pressed),
        "up" => Ok(ButtonState::Released),
        _ => Err("expected down or up".into()),
    }
}

/// Virtual input devices plus the coordinate space commands move in.
struct Injector {
    pointer: ZwlrVirtualPointerV1,
    keyboard: ZwpVirtualKeyboardV1,
    extent: Extent,
}

impl Injector {
    fn move_to(&self, time_ms: u32, x: &str, y: &str) -> Result<()> {
        let Extent { width, height } = self.extent;
        self.pointer
            .motion_absolute(time_ms, x.parse()?, y.parse()?, width, height);

        Ok(())
    }

    /// Apply one command line to the virtual devices without sending the frame.
    fn apply(&self, line: &str, time_ms: u32) -> Result<()> {
        let words: Vec<_> = line.split_whitespace().collect();

        match words.as_slice() {
            ["move", x, y] => self.move_to(time_ms, x, y)?,
            ["key", code, edge] => {
                let pressed = button_state(edge)? == ButtonState::Pressed;
                self.keyboard
                    .key(time_ms, code.parse()?, u32::from(pressed));
            }
            ["modifiers", mask] => self.keyboard.modifiers(mask.parse()?, 0, 0, 0),
            ["button", name, edge] => {
                let button = button_code(name)?;
                self.pointer.button(time_ms, button, button_state(edge)?);
            }
            // A raw axis value (`scroll 15`); `scroll up|down [NOTCHES]` sends wheel notches.
            ["scroll", amount] if amount.parse::<f64>().is_ok() => {
                self.pointer
                    .axis(time_ms, Axis::VerticalScroll, amount.parse()?);
            }
            ["drag", name, x, y] => {
                let button = button_code(name)?;
                self.move_to(time_ms, x, y)?;
                self.keyboard.modifiers(MASK_SUPER, 0, 0, 0);
                self.pointer.button(time_ms, button, ButtonState::Pressed);
                self.keyboard.modifiers(0, 0, 0, 0);
            }
            // Touchpad scrolling: `pan DY` moves the fingers, `pan-end` lifts them.
            ["pan", amount] => {
                self.pointer.axis_source(AxisSource::Finger);
                self.pointer
                    .axis(time_ms, Axis::VerticalScroll, amount.parse()?);
            }
            ["pan-end"] => {
                self.pointer.axis_source(AxisSource::Finger);
                self.pointer.axis_stop(time_ms, Axis::VerticalScroll);
            }
            ["sleep", millis] => {
                std::thread::sleep(std::time::Duration::from_millis(millis.parse()?));
            }
            ["scroll", direction, notches @ ..] => {
                let notches: i32 = notches.first().map_or(Ok(1), |count| count.parse())?;

                let sign = match *direction {
                    "up" => -1,
                    "down" => 1,
                    _ => return Err("expected up or down".into()),
                };

                self.pointer.axis_source(AxisSource::Wheel);

                for _ in 0..notches {
                    let units = NOTCH_UNITS * f64::from(sign);
                    self.pointer.axis(time_ms, Axis::VerticalScroll, units);
                    self.pointer
                        .axis_discrete(time_ms, Axis::VerticalScroll, units, sign);
                }
            }
            _ => return Err(COMMAND_USAGE.into()),
        }

        Ok(())
    }
}

/// Without `args`, print `ready` and run one command per stdin line.
/// Otherwise run `args` joined as a single command.
pub fn run(args: &[String]) -> Result<()> {
    let conn = private_connection()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let queue_handle = queue.handle();
    let manager = globals.bind::<ZwlrVirtualPointerManagerV1, _, _>(&queue_handle, 1..=1, ())?;
    let pointer = manager.create_virtual_pointer(None, &queue_handle, ());
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(&queue_handle, 1..=1, ())?;
    let keyboard = globals
        .bind::<ZwpVirtualKeyboardManagerV1, _, _>(&queue_handle, 1..=1, ())?
        .create_virtual_keyboard(&seat, &queue_handle, ());
    let injector = Injector {
        pointer,
        keyboard,
        extent: pointer_extent()?,
    };

    let mut send = |line: &str| -> Result<()> {
        let sent_at_nanos = monotonic_ns();
        let mut protocol_time_ms = (sent_at_nanos / 1_000_000) as u32;
        let mut line = line;

        if let Some((stamp, rest)) = line
            .strip_prefix('@')
            .and_then(|stamped| stamped.split_once(' '))
        {
            protocol_time_ms = stamp.parse()?;
            line = rest;
        }

        injector.apply(line, protocol_time_ms)?;
        injector.pointer.frame();
        queue.roundtrip(&mut State)?;
        println!("{sent_at_nanos}");
        Ok(())
    };

    if args.is_empty() {
        println!("ready");

        for line in io::stdin().lock().lines() {
            send(&line?)?;
        }
    } else {
        send(&args.join(" "))?;
    }

    Ok(())
}
