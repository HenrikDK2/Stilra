#![forbid(unsafe_code)]
mod support;
use std::{env, io, os::unix::net::UnixStream, process::Command};
use stilra_x11::wm::Atoms;
use stilra_x11::{Event, Geometry, ROOT_EVENTS};
use support::Driver;

/// Length of a hex-encoded MIT-MAGIC-COOKIE-1 secret in `xauth list` output.
const COOKIE_HEX_LEN: usize = 32;

/// Number of ConfigureWindow values: x, y, width, height, border, sibling, stack mode.
const CONFIGURE_VALUE_COUNT: usize = 7;

/// Validated command line: the display name and its local number.
struct Arguments {
    display: String,
    display_number: u16,
}

fn main() -> io::Result<()> {
    let arguments = parse_arguments()?;
    let cookie = read_cookie(&arguments.display);
    let socket_path = format!("/tmp/.X11-unix/X{}", arguments.display_number);
    let mut driver = Driver::new(UnixStream::connect(socket_path)?, cookie.as_deref())?;
    let root = driver.connection.setup().unwrap().screens[0].root;

    driver.connection.select_input(root, ROOT_EVENTS)?;
    let atoms = driver.atoms()?;
    become_window_manager(&mut driver, &atoms, root)?;

    loop {
        match driver.event()? {
            Event::MapRequest { window, .. } => manage_window(&mut driver, &atoms, root, window)?,
            Event::ConfigureRequest {
                window,
                mask,
                geometry,
                sibling,
                stack_mode,
                ..
            } => grant_configure(&mut driver, window, mask, geometry, sibling, stack_mode)?,
            _ => {}
        }
    }
}

/// Parses `:N [--allow-live]`. Display :0 needs `--allow-live`.
fn parse_arguments() -> io::Result<Arguments> {
    let mut allow_live = false;
    let mut display = None;

    for argument in env::args().skip(1) {
        if argument == "--allow-live" {
            allow_live = true
        } else if display.replace(argument).is_some() {
            return Err(io::Error::other("expected one display"));
        }
    }

    let display =
        display.ok_or_else(|| io::Error::other("usage: x11-wm-probe :N [--allow-live]"))?;
    let display_number = display
        .strip_prefix(':')
        .and_then(|number| number.parse::<u16>().ok())
        .ok_or_else(|| io::Error::other("expected local :N display"))?;

    if display_number == 0 && !allow_live {
        return Err(io::Error::other("display :0 requires --allow-live"));
    }

    Ok(Arguments {
        display,
        display_number,
    })
}

/// Looks up the display's MIT-MAGIC-COOKIE-1 secret with `xauth list`.
fn read_cookie(display: &str) -> Option<Vec<u8>> {
    let output = Command::new("xauth")
        .args(["list", display])
        .output()
        .ok()?;
    let listing = String::from_utf8(output.stdout).ok()?;

    listing.lines().find_map(parse_cookie_line)
}

/// Parses one `host family cookie-name hex-secret` line of `xauth list`.
fn parse_cookie_line(line: &str) -> Option<Vec<u8>> {
    let mut fields = line.split_whitespace();
    fields.next()?;

    if fields.next()? != "MIT-MAGIC-COOKIE-1" {
        return None;
    }

    let hex = fields.next()?.as_bytes();

    if hex.len() != COOKIE_HEX_LEN {
        return None;
    }

    hex.as_chunks::<2>()
        .0
        .iter()
        .map(|digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok())
        .collect()
}

/// Owns WM_S0, announces the manager and publishes the EWMH check window.
fn become_window_manager(driver: &mut Driver, atoms: &Atoms, root: u32) -> io::Result<()> {
    let owner = driver
        .connection
        .allocate_id()
        .ok_or_else(|| io::Error::other("no XIDs"))?;
    driver.connection.create_window(owner, root)?;

    let sequence = atoms.acquire(&mut driver.connection, owner, 0)?;
    let selection_owner = driver.reply(sequence, |reply| Ok(reply.id()))?;

    if selection_owner != owner {
        return Err(io::Error::other("WM selection unavailable"));
    }

    atoms.announce(&mut driver.connection, root, owner, 0)?;
    atoms.publish(
        &mut driver.connection,
        root,
        owner,
        "wm-x11 probe",
        &[atoms.check, atoms.net_name, atoms.active],
    )?;

    Ok(())
}

/// Prints class, title and type of a new window, then maps and focuses it.
fn manage_window(driver: &mut Driver, atoms: &Atoms, root: u32, window: u32) -> io::Result<()> {
    let class = read_class(driver, atoms, window)?;
    let title = read_title(driver, atoms, window)?;
    let window_type = read_window_type(driver, atoms, window)?;

    println!("{window:#x} class={class} title={title} type={window_type}");

    driver.connection.map_window(window)?;
    driver.connection.set_input_focus(window, 0)?;
    atoms.set_active(&mut driver.connection, root, window)?;

    Ok(())
}

/// WM_CLASS class name, empty when missing.
fn read_class(driver: &mut Driver, atoms: &Atoms, window: u32) -> io::Result<String> {
    let sequence = atoms.read(&mut driver.connection, window, atoms.class)?;

    driver.reply(sequence, |reply| {
        let class_name = reply
            .property()?
            .class()
            .map(|(_, class)| String::from_utf8_lossy(class).into_owned());

        Ok(class_name.unwrap_or_default())
    })
}

/// `_NET_WM_NAME`, falling back to WM_NAME. Empty when neither is set.
fn read_title(driver: &mut Driver, atoms: &Atoms, window: u32) -> io::Result<String> {
    let mut title = String::new();

    for atom in [atoms.net_name, atoms.name] {
        let sequence = atoms.read(&mut driver.connection, window, atom)?;
        title = driver.reply(sequence, |reply| {
            Ok(String::from_utf8_lossy(reply.property()?.data).into_owned())
        })?;

        if !title.is_empty() {
            break;
        }
    }

    Ok(title)
}

/// Name of the first `_NET_WM_WINDOW_TYPE` atom, or "normal" when unset.
fn read_window_type(driver: &mut Driver, atoms: &Atoms, window: u32) -> io::Result<String> {
    let sequence = atoms.read(&mut driver.connection, window, atoms.window_type)?;
    let first_type = driver.reply(sequence, |reply| {
        Ok(reply.property()?.words().and_then(|mut words| words.next()))
    })?;

    let Some(type_atom) = first_type else {
        return Ok("normal".into());
    };

    let sequence = driver.connection.get_atom_name(type_atom)?;

    driver.reply(sequence, |reply| {
        Ok(String::from_utf8_lossy(reply.atom_name()?).into_owned())
    })
}

/// Grants exactly the fields the client asked to change.
fn grant_configure(
    driver: &mut Driver,
    window: u32,
    mask: u16,
    geometry: Geometry,
    sibling: u32,
    stack_mode: u8,
) -> io::Result<()> {
    let all_values = [
        geometry.x as u32,
        geometry.y as u32,
        geometry.width.into(),
        geometry.height.into(),
        geometry.border.into(),
        sibling,
        stack_mode.into(),
    ];
    let mut granted = [0; CONFIGURE_VALUE_COUNT];
    let mut granted_count = 0;

    for (bit, value) in all_values.into_iter().enumerate() {
        if mask & (1 << bit) != 0 {
            granted[granted_count] = value;
            granted_count += 1
        }
    }

    driver
        .connection
        .configure_window(window, mask, &granted[..granted_count])?;

    Ok(())
}
