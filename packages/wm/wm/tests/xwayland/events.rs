//! Blocking waits on X11 and client events shared by the XWayland flows.

use super::*;

pub(super) fn geometry(driver: &mut Driver, id: u32, width: u16, height: u16) -> io::Result<()> {
    eprintln!("waiting for window {id:#x} geometry {width}x{height}");

    loop {
        if matches!(
            driver.event()?,
            Event::Configure { window, geometry, .. }
                if window == id && geometry.width == width && geometry.height == height
        ) {
            return Ok(());
        }
    }
}

pub(super) fn key(driver: &mut Driver, id: u32, expected: u8, down: bool) -> io::Result<()> {
    loop {
        if matches!(
            driver.event()?,
            Event::Key { window, code, pressed }
                if window == id && code == expected && pressed == down
        ) {
            return Ok(());
        }
    }
}

pub(super) fn wait_line(reader: &mut impl BufRead, expected: &str) -> io::Result<()> {
    eprintln!("waiting for client event {expected:?}");
    let mut text = String::new();

    loop {
        text.clear();

        if reader.read_line(&mut text)? == 0 {
            return Err(io::Error::other(format!("EOF waiting for {expected}")));
        }

        if text.trim() == expected {
            return Ok(());
        }
    }
}

pub(super) fn focused(driver: &mut Driver, id: u32) -> io::Result<()> {
    loop {
        if matches!(driver.event()?,Event::Focus{window,entered:true} if window==id) {
            return Ok(());
        }
    }
}
