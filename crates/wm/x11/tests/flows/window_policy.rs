use crate::support::{Server, set_words, sync, wait_for, window};
use std::io;
use wm_x11::{Event, ROOT_EVENTS};

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
pub(crate) fn run(server: &Server) -> io::Result<()> {
    let mut wm = server.connect()?;
    let mut client = server.connect()?;
    let root = wm.c.setup().unwrap().screens[0].root;
    wm.c.select_input(root, ROOT_EVENTS)?;
    let a = wm.atoms()?;
    let w = window(&mut client, root)?;
    client.c.configure_window(w, 15, &[5, 7, 90, 80])?;
    client.c.flush()?;
    wait_for(&mut wm, |event| {
        if let Event::ConfigureRequest {
            window,
            mask,
            geometry: g,
            ..
        } = event
        {
            assert_eq!(
                (window, mask, g.x, g.y, g.width, g.height),
                (w, 15, 5, 7, 90, 80)
            );
            true
        } else {
            false
        }
    })?;
    wm.c.configure_window(w, 15, &[5, 7, 90, 80])?;
    let seq = wm.c.get_geometry(w)?;
    wm.reply(seq, |r| {
        let g = r.geometry();
        assert_eq!((g.x, g.y, g.width, g.height), (5, 7, 90, 80));
        Ok(())
    })?;
    let popup = window(&mut client, root)?;
    client.c.set_override_redirect(popup, true)?;
    client.c.map_window(popup)?;
    client.c.flush()?;
    wait_for(&mut wm, |e| match e {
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
    let seq = wm.c.get_window_attributes(popup)?;
    assert!(wm.reply(seq, |r| Ok(r.override_redirect()))?);
    for pass in 0..2 {
        client.c.map_window(w)?;
        client.c.flush()?;
        wait_for(
            &mut wm,
            |e| matches!(e,Event::MapRequest{window,..} if window==w),
        )?;
        wm.c.map_window(w)?;
        wait_for(&mut wm, |e| matches!(e,Event::Map{window,..} if window==w))?;
        if pass == 0 {
            client.c.unmap_window(w)?;
            client.c.flush()?;
            wait_for(
                &mut wm,
                |e| matches!(e,Event::Unmap{window,..} if window==w),
            )?;
        }
    }
    wm.c.select_input(w, 1 << 22)?;
    sync(&mut wm)?;
    client
        .c
        .change_property(w, a.net_name, a.utf8, 8, b"updated")?;
    client.c.flush()?;
    wait_for(
        &mut wm,
        |e| matches!(e,Event::Property{window,atom,deleted:false,..} if window==w && atom==a.net_name),
    )?;
    let seq = a.read(&mut wm.c, w, a.net_name)?;
    wm.reply(seq, |r| {
        assert!(matches!(
            a.metadata(a.net_name, &r.property()?),
            Some(wm_x11::wm::Metadata::Title {
                bytes: b"updated",
                ..
            })
        ));
        Ok(())
    })?;
    client.c.delete_property(w, a.net_name)?;
    client.c.flush()?;
    wait_for(
        &mut wm,
        |e| matches!(e,Event::Property{window,atom,deleted:true,..} if window==w && atom==a.net_name),
    )?;
    let seq = a.read(&mut wm.c, w, a.net_name)?;
    wm.reply(seq, |r| {
        assert_eq!(r.property()?.kind, 0);
        Ok(())
    })?;
    a.take_focus(&mut wm.c, w, 123)?;
    wm.c.flush()?;
    assert!(
        matches!(client.event()?,Event::ClientMessage{window,kind,format:32,data} if window==w && kind==a.protocols && data[..2]==[a.take_focus,123])
    );
    client.c.set_input_focus(w, 0)?;
    sync(&mut client)?;
    a.set_active(&mut wm.c, root, w)?;
    let seq = a.read(&mut wm.c, root, a.active)?;
    wm.reply(seq, |r| {
        assert_eq!(r.property()?.data, w.to_le_bytes());
        Ok(())
    })?;
    client
        .c
        .client_message(root, ROOT_EVENTS, w, a.state, [1, a.fullscreen, 0, 1, 0])?;
    client.c.flush()?;
    wait_for(&mut wm, |e| {
        a.fullscreen_request(e, false) == Some((w, true))
    })?;
    a.set_fullscreen(&mut wm.c, w, &[], true, &mut Vec::new())?;
    let seq = a.read(&mut wm.c, w, a.state)?;
    wm.reply(seq, |r| {
        assert_eq!(r.property()?.data, a.fullscreen.to_le_bytes());
        Ok(())
    })?;
    let serial = 0xfedcba9876543210_u64;
    set_words(
        &mut client,
        w,
        a.surface_serial,
        6,
        &[serial as u32, (serial >> 32) as u32],
    )?;
    client.c.client_message(
        root,
        ROOT_EVENTS,
        w,
        a.surface_serial,
        [serial as u32, (serial >> 32) as u32, 0, 0, 0],
    )?;
    client
        .c
        .client_message(root, ROOT_EVENTS, w, a.surface_id, [77, 0, 0, 0, 0])?;
    client.c.flush()?;
    wait_for(&mut wm, |e| {
        a.surface_serial_message(e) == Some((w, serial))
    })?;
    wait_for(&mut wm, |e| a.surface_id(e) == Some((w, 77)))?;
    let seq = a.read(&mut wm.c, w, a.surface_serial)?;
    wm.reply(seq, |r| {
        assert_eq!(a.surface_serial(&r.property()?), Some(serial));
        Ok(())
    })?;
    client.c.reparent_window(w, popup, -5, 9)?;
    client.c.flush()?;
    wait_for(
        &mut wm,
        |e| matches!(e,Event::Reparent{window,parent,x:-5,y:9,..} if window==w && parent==popup),
    )?;
    wm.c.kill_client(w)?;
    sync(&mut wm)?;
    assert_eq!(
        client.c.read().unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    Ok(())
}
