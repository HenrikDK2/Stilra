use crate::support::Server;
use std::io;
use wm_x11::{Event, Packet, ROOT_EVENTS};

pub(crate) fn run(server: &Server) -> io::Result<()> {
    let mut d = server.connect()?;
    let root = d.c.setup().unwrap().screens[0].root;
    d.c.select_input(root, ROOT_EVENTS)?;
    let a = d.atoms()?;
    let owner = d.c.allocate_id().unwrap();
    d.c.create_window(owner, root)?;
    let seq = a.acquire(&mut d.c, owner, 0)?;
    assert_eq!(d.reply(seq, |r| Ok(r.id()))?, owner);
    a.announce(&mut d.c, root, owner, 0)?;
    a.publish(
        &mut d.c,
        root,
        owner,
        "wm-x11 test",
        &[a.check, a.net_name, a.active],
    )?;
    let seq = a.read(&mut d.c, root, a.check)?;
    d.reply(seq, |r| {
        assert_eq!(r.property()?.words().unwrap().next(), Some(owner));
        Ok(())
    })?;
    let mut second = server.connect()?;
    let seq = second.c.select_input(root, ROOT_EVENTS)?;
    second.c.flush()?;
    loop {
        second.c.read()?;
        if let Some(p) = second.c.next_packet()? {
            assert!(matches!(p,Packet::Error{sequence,code:10,..} if sequence==seq));
            break;
        }
    }
    let mut client = second;
    let window = client.c.allocate_id().unwrap();
    client.c.create_window(window, root)?;
    client
        .c
        .change_property(window, a.class, 31, 8, b"probe\0Probe\0")?;
    client.c.change_property(window, a.name, 31, 8, b"probe")?;
    client
        .c
        .change_property(window, a.protocols, 4, 32, &a.delete.to_le_bytes())?;
    client.c.map_window(window)?;
    client.c.flush()?;
    loop {
        if matches!(d.event()?,Event::MapRequest{window:w,..} if w==window) {
            break;
        }
    }
    let seq = a.read(&mut d.c, window, a.class)?;
    d.reply(seq, |r| {
        assert_eq!(
            r.property()?.class(),
            Some((b"probe".as_slice(), b"Probe".as_slice()))
        );
        Ok(())
    })?;
    d.c.configure_window(window, 15, &[12, 23, 320, 240])?;
    d.c.map_window(window)?;
    loop {
        if matches!(d.event()?,Event::Map{window:w,..} if w==window) {
            break;
        }
    }
    let seq = d.c.get_geometry(window)?;
    d.reply(seq, |r| {
        let g = r.geometry();
        assert_eq!((g.x, g.y, g.width, g.height), (12, 23, 320, 240));
        Ok(())
    })?;
    d.c.set_input_focus(window, 0)?;
    let seq = d.c.get_input_focus()?;
    assert_eq!(d.reply(seq, |r| Ok(r.id()))?, window);
    a.delete_window(&mut d.c, window, 0)?;
    d.c.flush()?;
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
        (window, a.protocols, 32, a.delete)
    );
    client.c.destroy_window(window)?;
    client.c.flush()?;
    loop {
        if matches!(d.event()?,Event::Destroy{window:w,..} if w==window) {
            break;
        }
    }

    d.c.destroy_window(owner)?;
    let seq = d.c.get_selection_owner(a.wm_selection)?;
    assert_eq!(d.reply(seq, |r| Ok(r.id()))?, 0);
    drop(d);
    Ok(())
}
