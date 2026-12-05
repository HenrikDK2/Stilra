use crate::support::{
    ATOM_STRING, Driver, EVENT_MASK_PROPERTY_CHANGE, Server, root_window, sync, window,
};

use std::io;
use std::os::unix::net::UnixStream;
use stilra_x11::{Event, PropertyRange};

/// Distinct predefined atom IDs let the observer verify every payload.
const PROPERTIES: u32 = 64;

/// Bytes per property; the full burst is 3 MiB.
const PROPERTY_BYTES: usize = 49152;

/// Words requested per read, enough for one whole property.
const READ_WORDS: u32 = 16384;

pub(crate) fn run(server: &Server) -> io::Result<()> {
    let mut observer = server.connect()?;
    let mut writer = connect_nonblocking_writer(server)?;
    let root = root_window(&observer);
    let target = window(&mut observer, root)?;

    observer
        .c
        .select_input(target, EVENT_MASK_PROPERTY_CHANGE)?;
    observer.c.grab_server()?;
    sync(&mut observer)?;

    queue_property_burst(&mut writer, target)?;
    observer.c.ungrab_server()?;

    drain_while_server_consumes(&mut observer, &mut writer, target)?;

    verify_payloads(&mut observer, target)
}

/// Connects a driver whose socket is switched to nonblocking mode after setup.
fn connect_nonblocking_writer(server: &Server) -> io::Result<Driver> {
    let stream = UnixStream::connect(&server.socket)?;
    let mode = stream.try_clone()?;
    let cookie = server.cookie.as_ref().map(|cookie| cookie.as_slice());
    let writer = Driver::new(stream, cookie)?;
    mode.set_nonblocking(true)?;

    Ok(writer)
}

/// Queues more data than the grabbed server's socket buffer holds.
fn queue_property_burst(writer: &mut Driver, target: u32) -> io::Result<()> {
    for atom in 1..=PROPERTIES {
        let payload = [atom as u8; PROPERTY_BYTES];
        writer
            .c
            .change_property(target, atom, ATOM_STRING, 8, &payload)?;
    }

    writer.c.flush()?;
    assert!(
        writer.c.wants_write(),
        "3 MiB burst must exceed the grabbed server's socket buffer"
    );

    Ok(())
}

/// A PropertyNotify acknowledges server consumption and drives the next
/// nonblocking flush. The outer timeout detects a blocking writer.
fn drain_while_server_consumes(
    observer: &mut Driver,
    writer: &mut Driver,
    target: u32,
) -> io::Result<()> {
    for expected_atom in 1..=PROPERTIES {
        let event = observer.event()?;

        assert!(
            matches!(
                event,
                Event::Property { window, atom, deleted: false, .. }
                    if window == target && atom == expected_atom
            ),
            "unexpected event {event:?}"
        );
        writer.c.flush()?;
    }

    assert!(!writer.c.wants_write());

    Ok(())
}

/// Reads every property back and checks its size and fill byte.
fn verify_payloads(observer: &mut Driver, target: u32) -> io::Result<()> {
    let range = PropertyRange {
        offset: 0,
        length: READ_WORDS,
    };

    for atom in 1..=PROPERTIES {
        let sequence = observer
            .c
            .get_property(target, atom, ATOM_STRING, range, false)?;

        observer.reply(sequence, |reply| {
            let property = reply.property()?;

            assert_eq!(property.remaining, 0);
            assert_eq!(property.data.len(), PROPERTY_BYTES);
            assert!(property.data.iter().all(|&byte| byte == atom as u8));

            Ok(())
        })?;
    }

    Ok(())
}
