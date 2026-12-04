use crate::support::{Driver, Server, sync, window};
use std::io;
use std::os::unix::net::UnixStream;
use wm_x11::Event;

#[expect(
    clippy::items_after_statements,
    reason = "quality backlog: move local items"
)]
pub(crate) fn run(server: &Server) -> io::Result<()> {
    let mut observer = server.connect()?;
    let stream = UnixStream::connect(&server.socket)?;
    let mode = stream.try_clone()?;
    let mut writer = Driver::new(
        stream,
        server.cookie.as_ref().map(|cookie| cookie.as_slice()),
    )?;
    mode.set_nonblocking(true)?;
    let root = observer.c.setup().unwrap().screens[0].root;
    let w = window(&mut observer, root)?;
    observer.c.select_input(w, 1 << 22)?;
    observer.c.grab_server()?;
    sync(&mut observer)?;
    // Distinct predefined atom IDs let the observer verify every payload.
    const PROPERTIES: u32 = 64;
    for atom in 1..=PROPERTIES {
        writer
            .c
            .change_property(w, atom, 31, 8, &[atom as u8; 49152])?;
    }
    writer.c.flush()?;
    assert!(
        writer.c.wants_write(),
        "3 MiB burst must exceed the grabbed server's socket buffer"
    );
    observer.c.ungrab_server()?;
    // A PropertyNotify acknowledges server consumption and drives the next
    // nonblocking flush. The outer timeout detects a blocking writer.
    for atom in 1..=PROPERTIES {
        assert!(
            matches!(observer.event()?,Event::Property{window,atom:a,deleted:false,..} if window==w && a==atom)
        );
        writer.c.flush()?;
    }
    assert!(!writer.c.wants_write());
    for atom in 1..=PROPERTIES {
        let seq = observer.c.get_property(w, atom, 31, 0, 16384, false)?;
        observer.reply(seq, |r| {
            let p = r.property()?;
            assert_eq!(p.remaining, 0);
            assert_eq!(p.data.len(), 49152);
            assert!(p.data.iter().all(|&b| b == atom as u8));
            Ok(())
        })?;
    }
    Ok(())
}
