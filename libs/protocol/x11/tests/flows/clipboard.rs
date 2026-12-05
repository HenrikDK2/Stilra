use crate::support::{ATOM_STRING, Driver, Server, root_window, sync, wait_for, window};
use std::io;
use stilra_x11::{Event, PropertyRange};

/// Extensions the flow needs, with the (major, minor) version it requests.
const COMPOSITE_VERSION: (u32, u32) = (0, 4);
const XFIXES_VERSION: (u32, u32) = (1, 0);

/// XFixes selection event mask: owner change, window destroy and client close.
const XFIXES_SELECTION_EVENTS: u32 = 0b111;

/// XFixes selection event subtype SetSelectionOwner.
const XFIXES_SUBTYPE_SET_OWNER: u8 = 0;

/// Words requested when reading the transferred text.
const READ_WORDS: u32 = 100;

const CLIPBOARD_TEXT: &[u8] = b"clipboard text";

/// The four atoms/windows that identify one selection transfer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Transfer {
    owner: u32,
    requestor: u32,
    selection: u32,
    target: u32,
    property: u32,
}

pub(crate) fn run(server: &Server) -> io::Result<()> {
    let mut manager = server.connect()?;
    let mut client = server.connect()?;
    let root = root_window(&manager);
    let owner = window(&mut client, root)?;
    let requestor = window(&mut manager, root)?;
    let selection = intern(&mut manager, b"CLIPBOARD")?;

    enable_extensions(&mut manager, root, requestor, selection)?;
    sync(&mut manager)?;

    own_selection(&mut client, &mut manager, owner, requestor, selection)?;

    let transfer = Transfer {
        owner,
        requestor,
        selection,
        target: ATOM_STRING,
        property: selection,
    };

    request_conversion(&mut manager, &mut client, transfer)?;
    read_transferred_text(&mut manager, transfer)?;

    take_ownership_and_expect_clear(&mut manager, &mut client, transfer)
}

fn intern(driver: &mut Driver, name: &[u8]) -> io::Result<u32> {
    let sequence = driver.c.intern_atom(name, false)?;

    driver.reply(sequence, |reply| Ok(reply.id()))
}

/// Enables Composite redirection and XFixes selection events on `requestor`.
fn enable_extensions(
    manager: &mut Driver,
    root: u32,
    requestor: u32,
    selection: u32,
) -> io::Result<()> {
    for (name, version) in [
        (b"Composite".as_slice(), COMPOSITE_VERSION),
        (b"XFIXES", XFIXES_VERSION),
    ] {
        let sequence = manager.c.query_extension(name)?;
        let extension = manager.reply(sequence, |reply| {
            Ok(reply.extension().expect("required Xvfb extension"))
        })?;

        let (major, minor) = version;
        let sequence = manager.c.extension_version(extension, major, minor)?;
        manager.reply(sequence, |reply| {
            assert!(reply.id() >= major);

            Ok(())
        })?;

        if name == b"Composite" {
            manager
                .c
                .composite_redirect_subwindows(extension, root, true)?;
        } else {
            manager.c.xfixes_select_selection_input(
                extension,
                requestor,
                selection,
                XFIXES_SELECTION_EVENTS,
            )?;
        }
    }

    Ok(())
}

/// The client takes the selection; the manager sees the owner change.
fn own_selection(
    client: &mut Driver,
    manager: &mut Driver,
    owner: u32,
    requestor: u32,
    selection: u32,
) -> io::Result<()> {
    client.c.set_selection_owner(owner, selection, 0)?;
    client.c.flush()?;

    wait_for(manager, |event| {
        matches!(
            event,
            Event::SelectionOwner {
                window,
                owner: new_owner,
                selection: changed,
                subtype: XFIXES_SUBTYPE_SET_OWNER,
                ..
            } if window == requestor && new_owner == owner && changed == selection
        )
    })?;

    let sequence = manager.c.get_selection_owner(selection)?;
    assert_eq!(manager.reply(sequence, |reply| Ok(reply.id()))?, owner);

    Ok(())
}

/// The manager asks for a conversion; the client answers with the text.
fn request_conversion(
    manager: &mut Driver,
    client: &mut Driver,
    transfer: Transfer,
) -> io::Result<()> {
    let Transfer {
        requestor,
        selection,
        target,
        property,
        ..
    } = transfer;

    manager
        .c
        .convert_selection(requestor, selection, target, property, 0)?;
    manager.c.flush()?;

    let Event::SelectionRequest {
        time,
        owner,
        requestor,
        selection,
        target,
        property,
    } = client.event()?
    else {
        panic!("expected SelectionRequest")
    };

    let received = Transfer {
        owner,
        requestor,
        selection,
        target,
        property,
    };

    assert_eq!(received, transfer);

    client
        .c
        .change_property(requestor, property, target, 8, CLIPBOARD_TEXT)?;
    client
        .c
        .selection_notify(requestor, selection, target, property, time)?;
    client.c.flush()?;

    wait_for(manager, |event| {
        matches!(
            event,
            Event::SelectionNotify {
                requestor: notified_requestor,
                selection: notified_selection,
                target: notified_target,
                property: notified_property,
                ..
            } if (notified_requestor, notified_selection, notified_target, notified_property)
                == (requestor, selection, target, property)
        )
    })
}

/// Reads and deletes the transferred property, checking type, format and text.
fn read_transferred_text(manager: &mut Driver, transfer: Transfer) -> io::Result<()> {
    let range = PropertyRange {
        offset: 0,
        length: READ_WORDS,
    };

    let sequence = manager.c.get_property(
        transfer.requestor,
        transfer.property,
        transfer.target,
        range,
        true,
    )?;

    manager.reply(sequence, |reply| {
        let property = reply.property()?;

        assert_eq!(
            (property.kind, property.format, property.data),
            (transfer.target, 8, CLIPBOARD_TEXT)
        );

        Ok(())
    })
}

/// The manager takes the selection; the previous owner is told it lost it.
fn take_ownership_and_expect_clear(
    manager: &mut Driver,
    client: &mut Driver,
    transfer: Transfer,
) -> io::Result<()> {
    manager
        .c
        .set_selection_owner(transfer.requestor, transfer.selection, 0)?;
    manager.c.flush()?;

    wait_for(client, |event| {
        matches!(
            event,
            Event::SelectionClear { owner, selection, .. }
                if owner == transfer.owner && selection == transfer.selection
        )
    })
}
