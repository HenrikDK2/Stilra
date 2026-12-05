//! Panel color control client (`panel-color`) for the brightness and night light flow.
//!
//! Binds `wm_panel_v1` version 3 and prints `brightness <percent>` and
//! `night-light <on> <kelvin>` for every event. Stdin commands: `b PERCENT`
//! sends `set_brightness`, `n ON KELVIN` sends `set_night_light`, `s` only syncs, `x` exits.
//! Each command prints `synced` once the compositor answered it.
use stilra_panel_protocol::panel::wm_panel_v1::{self as panel, WmPanelV1};
use std::io::BufRead;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::GlobalListContents,
    protocol::wl_registry::WlRegistry,
};

struct Colors;

impl Dispatch<WlRegistry, GlobalListContents> for Colors {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WmPanelV1, ()> for Colors {
    fn event(
        _: &mut Self,
        _: &WmPanelV1,
        event: panel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            panel::Event::Brightness { percent } => eprintln!("brightness {percent}"),
            panel::Event::NightLight { on, kelvin } => eprintln!("night-light {on} {kelvin}"),
            _ => {}
        }
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (_, globals, mut queue) = crate::harness::connect::<Colors>()?;
    let handle = queue.handle();
    let panel: WmPanelV1 = globals.bind(&handle, 3..=3, ())?;
    let mut state = Colors;

    queue.roundtrip(&mut state)?;
    eprintln!("synced");

    for command in std::io::stdin().lock().lines() {
        let command = command?;
        let mut words = command.split_whitespace();

        match words.next() {
            Some("b") => panel.set_brightness(words.next().unwrap_or("0").parse()?),
            Some("n") => {
                let on = words.next().unwrap_or("0").parse()?;
                panel.set_night_light(on, words.next().unwrap_or("0").parse()?);
            }
            Some("s") => {}
            Some("x") => break,
            other => return Err(format!("unknown command {other:?}").into()),
        }

        queue.roundtrip(&mut state)?;
        eprintln!("synced");
    }

    Ok(())
}
