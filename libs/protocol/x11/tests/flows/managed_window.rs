use crate::support::{
    ATOM_ATOM, ATOM_STRING, CONFIGURE_GEOMETRY_MASK, Driver, ERROR_BAD_ACCESS, Server, root_window,
    wait_for,
};

use std::io;
use stilra_x11::wm::Atoms;
use stilra_x11::{Event, Packet, ROOT_EVENTS};

/// WM_CLASS value: instance name, NUL, class name, NUL.
const WM_CLASS_VALUE: &[u8] = b"probe\0Probe\0";

/// Geometry the manager grants when it maps the window.
const GRANTED_GEOMETRY: [u32; 4] = [12, 23, 320, 240];

pub(crate) fn run(server: &Server) -> io::Result<()> {
    let mut manager = server.connect()?;
    let root = root_window(&manager);

    manager.c.select_input(root, ROOT_EVENTS)?;
    let atoms = manager.atoms()?;
    let owner = become_window_manager(&mut manager, &atoms, root)?;

    let mut client = reject_second_manager(server, root)?;
    let window = create_client_window(&mut client, &atoms, root)?;

    wait_for(
        &mut manager,
        |event| matches!(event, Event::MapRequest { window: requested, .. } if requested == window),
    )?;
    check_class_property(&mut manager, &atoms, window)?;
    map_with_granted_geometry(&mut manager, window)?;
    check_focus(&mut manager, window)?;
    check_delete_message(&mut manager, &mut client, &atoms, window)?;

    client.c.destroy_window(window)?;
    client.c.flush()?;
    wait_for(
        &mut manager,
        |event| matches!(event, Event::Destroy { window: destroyed, .. } if destroyed == window),
    )?;

    release_manager_selection(&mut manager, &atoms, owner)
}

/// Owns WM_S0 and publishes the EWMH check window.
fn become_window_manager(manager: &mut Driver, atoms: &Atoms, root: u32) -> io::Result<u32> {
    let owner = manager.c.allocate_id().unwrap();
    manager.c.create_window(owner, root)?;

    let sequence = atoms.acquire(&mut manager.c, owner, 0)?;
    assert_eq!(manager.reply(sequence, |reply| Ok(reply.id()))?, owner);

    atoms.announce(&mut manager.c, root, owner, 0)?;
    atoms.publish(
        &mut manager.c,
        root,
        owner,
        "wm-x11 test",
        &[atoms.check, atoms.net_name, atoms.active],
    )?;

    let sequence = atoms.read(&mut manager.c, root, atoms.check)?;
    manager.reply(sequence, |reply| {
        assert_eq!(reply.property()?.words().unwrap().next(), Some(owner));

        Ok(())
    })?;

    Ok(owner)
}

/// A second client selecting root events gets BadAccess. Returns that client.
fn reject_second_manager(server: &Server, root: u32) -> io::Result<Driver> {
    let mut second = server.connect()?;
    let sequence = second.c.select_input(root, ROOT_EVENTS)?;
    second.c.flush()?;

    loop {
        second.c.read()?;

        if let Some(packet) = second.c.next_packet()? {
            assert!(matches!(
                packet,
                Packet::Error { sequence: failed, code: ERROR_BAD_ACCESS, .. } if failed == sequence
            ));

            return Ok(second);
        }
    }
}

/// Creates and maps a window with class, name and protocol properties.
fn create_client_window(client: &mut Driver, atoms: &Atoms, root: u32) -> io::Result<u32> {
    let window = client.c.allocate_id().unwrap();
    client.c.create_window(window, root)?;

    client
        .c
        .change_property(window, atoms.class, ATOM_STRING, 8, WM_CLASS_VALUE)?;
    client
        .c
        .change_property(window, atoms.name, ATOM_STRING, 8, b"probe")?;
    client.c.change_property(
        window,
        atoms.protocols,
        ATOM_ATOM,
        32,
        &atoms.delete.to_le_bytes(),
    )?;
    client.c.map_window(window)?;
    client.c.flush()?;

    Ok(window)
}

fn check_class_property(manager: &mut Driver, atoms: &Atoms, window: u32) -> io::Result<()> {
    let sequence = atoms.read(&mut manager.c, window, atoms.class)?;

    manager.reply(sequence, |reply| {
        assert_eq!(
            reply.property()?.class(),
            Some((b"probe".as_slice(), b"Probe".as_slice()))
        );

        Ok(())
    })
}

/// Configures and maps the window, then checks the granted geometry.
fn map_with_granted_geometry(manager: &mut Driver, window: u32) -> io::Result<()> {
    manager
        .c
        .configure_window(window, CONFIGURE_GEOMETRY_MASK, &GRANTED_GEOMETRY)?;
    manager.c.map_window(window)?;

    wait_for(
        manager,
        |event| matches!(event, Event::Map { window: mapped, .. } if mapped == window),
    )?;

    let sequence = manager.c.get_geometry(window)?;

    manager.reply(sequence, |reply| {
        let geometry = reply.geometry();
        let actual = [
            geometry.x as u32,
            geometry.y as u32,
            geometry.width.into(),
            geometry.height.into(),
        ];

        assert_eq!(actual, GRANTED_GEOMETRY);

        Ok(())
    })
}

fn check_focus(manager: &mut Driver, window: u32) -> io::Result<()> {
    manager.c.set_input_focus(window, 0)?;

    let sequence = manager.c.get_input_focus()?;
    assert_eq!(manager.reply(sequence, |reply| Ok(reply.id()))?, window);

    Ok(())
}

/// WM_DELETE_WINDOW reaches the client as a format-32 ClientMessage.
fn check_delete_message(
    manager: &mut Driver,
    client: &mut Driver,
    atoms: &Atoms,
    window: u32,
) -> io::Result<()> {
    atoms.delete_window(&mut manager.c, window, 0)?;
    manager.c.flush()?;

    let Event::ClientMessage {
        window: target,
        kind,
        format,
        data,
    } = client.event()?
    else {
        panic!("expected WM_DELETE_WINDOW")
    };

    assert_eq!(
        (target, kind, format, data[0]),
        (window, atoms.protocols, 32, atoms.delete)
    );

    Ok(())
}

/// Destroying the owner window releases WM_S0.
fn release_manager_selection(manager: &mut Driver, atoms: &Atoms, owner: u32) -> io::Result<()> {
    manager.c.destroy_window(owner)?;

    let sequence = manager.c.get_selection_owner(atoms.wm_selection)?;
    assert_eq!(manager.reply(sequence, |reply| Ok(reply.id()))?, 0);

    Ok(())
}
