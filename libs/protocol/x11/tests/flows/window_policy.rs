use crate::support::{
    ATOM_CARDINAL, CONFIGURE_GEOMETRY_MASK, Driver, EVENT_MASK_PROPERTY_CHANGE, Server,
    root_window, set_words, sync, wait_for, window,
};

use std::io;
use stilra_x11::wm::{Atoms, Metadata};
use stilra_x11::{Event, ROOT_EVENTS};

/// `_NET_WM_STATE` client message action Add.
const STATE_ACTION_ADD: u32 = 1;

/// Timestamp passed with WM_TAKE_FOCUS.
const FOCUS_TIME: u32 = 123;

/// Surface id sent with the WL_SURFACE_ID client message.
const SURFACE_ID: u32 = 77;

/// Wayland surface serial stored as two 32-bit halves.
const SURFACE_SERIAL: u64 = 0xfedc_ba98_7654_3210;

/// Geometry the client requests and the manager grants.
const REQUESTED_GEOMETRY: [u32; 4] = [5, 7, 90, 80];

/// Everything the steps share: the manager and client connections, the
/// client's managed window and the atoms interned by the manager.
struct Scene {
    manager: Driver,
    client: Driver,
    atoms: Atoms,
    root: u32,
    window: u32,
}

pub(crate) fn run(server: &Server) -> io::Result<()> {
    let mut manager = server.connect()?;
    let mut client = server.connect()?;
    let root = root_window(&manager);

    manager.c.select_input(root, ROOT_EVENTS)?;
    let atoms = manager.atoms()?;
    let window = window(&mut client, root)?;
    let mut scene = Scene {
        manager,
        client,
        atoms,
        root,
        window,
    };

    check_configure_request(&mut scene)?;
    let popup = check_override_redirect_map(&mut scene)?;
    check_map_requests(&mut scene)?;
    check_title_property(&mut scene)?;
    check_take_focus_and_active(&mut scene)?;
    check_fullscreen_message(&mut scene)?;
    check_surface_messages(&mut scene)?;

    check_reparent_and_kill(&mut scene, popup)
}

/// The client asks for a geometry; the manager sees the request and grants it.
fn check_configure_request(scene: &mut Scene) -> io::Result<()> {
    let window = scene.window;
    let mask = CONFIGURE_GEOMETRY_MASK;

    scene
        .client
        .c
        .configure_window(window, mask, &REQUESTED_GEOMETRY)?;
    scene.client.c.flush()?;

    wait_for(&mut scene.manager, |event| {
        let Event::ConfigureRequest {
            window: requested,
            mask: requested_mask,
            geometry,
            ..
        } = event
        else {
            return false;
        };

        let requested_geometry = [geometry.x, geometry.y].map(|value| value as u32);
        let requested_size = [geometry.width, geometry.height].map(u32::from);

        assert_eq!((requested, requested_mask), (window, mask));
        assert_eq!(
            [requested_geometry, requested_size].concat(),
            REQUESTED_GEOMETRY
        );

        true
    })?;

    scene
        .manager
        .c
        .configure_window(window, mask, &REQUESTED_GEOMETRY)?;
    let sequence = scene.manager.c.get_geometry(window)?;

    scene.manager.reply(sequence, |reply| {
        let geometry = reply.geometry();

        assert_eq!(
            (geometry.x, geometry.y, geometry.width, geometry.height),
            (5, 7, 90, 80)
        );

        Ok(())
    })
}

/// An override-redirect popup is mapped without a MapRequest.
fn check_override_redirect_map(scene: &mut Scene) -> io::Result<u32> {
    let popup = window(&mut scene.client, scene.root)?;

    scene.client.c.set_override_redirect(popup, true)?;
    scene.client.c.map_window(popup)?;
    scene.client.c.flush()?;

    wait_for(&mut scene.manager, |event| match event {
        Event::MapRequest { window, .. } if window == popup => {
            panic!("override-redirect map was intercepted")
        }
        Event::Map {
            window,
            override_redirect,
            ..
        } if window == popup => {
            assert!(override_redirect);
            true
        }
        _ => false,
    })?;

    let sequence = scene.manager.c.get_window_attributes(popup)?;
    assert!(
        scene
            .manager
            .reply(sequence, |reply| Ok(reply.override_redirect()))?
    );

    Ok(popup)
}

/// Map, unmap and map again: each map goes through a MapRequest.
fn check_map_requests(scene: &mut Scene) -> io::Result<()> {
    let target = scene.window;

    for pass in 0..2 {
        scene.client.c.map_window(target)?;
        scene.client.c.flush()?;

        wait_for(
            &mut scene.manager,
            |event| matches!(event, Event::MapRequest { window, .. } if window == target),
        )?;

        scene.manager.c.map_window(target)?;
        wait_for(
            &mut scene.manager,
            |event| matches!(event, Event::Map { window, .. } if window == target),
        )?;

        let first_pass = pass == 0;

        if first_pass {
            scene.client.c.unmap_window(target)?;
            scene.client.c.flush()?;

            wait_for(
                &mut scene.manager,
                |event| matches!(event, Event::Unmap { window, .. } if window == target),
            )?;
        }
    }

    Ok(())
}

/// Title changes and deletion arrive as PropertyNotify and read back.
fn check_title_property(scene: &mut Scene) -> io::Result<()> {
    let target = scene.window;
    let title_atom = scene.atoms.net_name;

    scene
        .manager
        .c
        .select_input(target, EVENT_MASK_PROPERTY_CHANGE)?;
    sync(&mut scene.manager)?;

    scene
        .client
        .c
        .change_property(target, title_atom, scene.atoms.utf8, 8, b"updated")?;
    scene.client.c.flush()?;
    wait_for_property_event(scene, title_atom, false)?;

    let sequence = scene.atoms.read(&mut scene.manager.c, target, title_atom)?;
    let atoms = &scene.atoms;

    scene.manager.reply(sequence, |reply| {
        let metadata = atoms.metadata(title_atom, &reply.property()?);

        assert!(matches!(
            metadata,
            Some(Metadata::Title {
                bytes: b"updated",
                ..
            })
        ));

        Ok(())
    })?;

    scene.client.c.delete_property(target, title_atom)?;
    scene.client.c.flush()?;
    wait_for_property_event(scene, title_atom, true)?;

    let sequence = scene.atoms.read(&mut scene.manager.c, target, title_atom)?;

    scene.manager.reply(sequence, |reply| {
        assert_eq!(reply.property()?.kind, 0);

        Ok(())
    })
}

/// Waits for a PropertyNotify on the managed window.
fn wait_for_property_event(scene: &mut Scene, property: u32, was_deleted: bool) -> io::Result<()> {
    let target = scene.window;

    wait_for(&mut scene.manager, |event| {
        matches!(
            event,
            Event::Property { window, atom, deleted, .. }
                if window == target && atom == property && deleted == was_deleted
        )
    })
}

/// WM_TAKE_FOCUS reaches the client; `_NET_ACTIVE_WINDOW` is published on root.
fn check_take_focus_and_active(scene: &mut Scene) -> io::Result<()> {
    let target = scene.window;
    let atoms = &scene.atoms;

    atoms.take_focus(&mut scene.manager.c, target, FOCUS_TIME)?;
    scene.manager.c.flush()?;

    let message = scene.client.event()?;

    assert!(matches!(
        message,
        Event::ClientMessage { window, kind, format: 32, data }
            if window == target
                && kind == atoms.protocols
                && data[..2] == [atoms.take_focus, FOCUS_TIME]
    ));

    scene.client.c.set_input_focus(target, 0)?;
    sync(&mut scene.client)?;

    atoms.set_active(&mut scene.manager.c, scene.root, target)?;
    let sequence = atoms.read(&mut scene.manager.c, scene.root, atoms.active)?;

    scene.manager.reply(sequence, |reply| {
        assert_eq!(reply.property()?.data, target.to_le_bytes());

        Ok(())
    })
}

/// A fullscreen state message is recognised and the state property is set.
fn check_fullscreen_message(scene: &mut Scene) -> io::Result<()> {
    let target = scene.window;
    let atoms = &scene.atoms;
    let data = [STATE_ACTION_ADD, atoms.fullscreen, 0, 1, 0];

    scene
        .client
        .c
        .client_message(scene.root, ROOT_EVENTS, target, atoms.state, data)?;
    scene.client.c.flush()?;

    wait_for(&mut scene.manager, |event| {
        atoms.fullscreen_request(event, false) == Some((target, true))
    })?;

    atoms.set_fullscreen(&mut scene.manager.c, target, &[], true, &mut Vec::new())?;
    let sequence = atoms.read(&mut scene.manager.c, target, atoms.state)?;

    scene.manager.reply(sequence, |reply| {
        assert_eq!(reply.property()?.data, atoms.fullscreen.to_le_bytes());

        Ok(())
    })
}

/// xwayland-shell serial and surface id messages decode, and the serial
/// property reads back.
fn check_surface_messages(scene: &mut Scene) -> io::Result<()> {
    let target = scene.window;
    let atoms = &scene.atoms;
    let serial_halves = [SURFACE_SERIAL as u32, (SURFACE_SERIAL >> 32) as u32];

    set_words(
        &mut scene.client,
        target,
        atoms.surface_serial,
        ATOM_CARDINAL,
        &serial_halves,
    )?;
    scene.client.c.client_message(
        scene.root,
        ROOT_EVENTS,
        target,
        atoms.surface_serial,
        [serial_halves[0], serial_halves[1], 0, 0, 0],
    )?;
    scene.client.c.client_message(
        scene.root,
        ROOT_EVENTS,
        target,
        atoms.surface_id,
        [SURFACE_ID, 0, 0, 0, 0],
    )?;
    scene.client.c.flush()?;

    wait_for(&mut scene.manager, |event| {
        atoms.surface_serial_message(event) == Some((target, SURFACE_SERIAL))
    })?;
    wait_for(&mut scene.manager, |event| {
        atoms.surface_id(event) == Some((target, SURFACE_ID))
    })?;

    let sequence = atoms.read(&mut scene.manager.c, target, atoms.surface_serial)?;

    scene.manager.reply(sequence, |reply| {
        assert_eq!(
            atoms.surface_serial(&reply.property()?),
            Some(SURFACE_SERIAL)
        );

        Ok(())
    })
}

/// Reparenting is reported; killing the client closes its connection.
fn check_reparent_and_kill(scene: &mut Scene, new_parent: u32) -> io::Result<()> {
    let target = scene.window;

    scene.client.c.reparent_window(target, new_parent, -5, 9)?;
    scene.client.c.flush()?;

    wait_for(&mut scene.manager, |event| {
        matches!(
            event,
            Event::Reparent { window, parent, x: -5, y: 9, .. }
                if window == target && parent == new_parent
        )
    })?;

    scene.manager.c.kill_client(target)?;
    sync(&mut scene.manager)?;

    assert_eq!(
        scene.client.c.read().unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );

    Ok(())
}
