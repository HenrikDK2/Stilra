use crate::support::{Server, sync, wait_for, window};
use std::io;
use wm_x11::Event;

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
pub(crate) fn run(server: &Server) -> io::Result<()> {
    let mut wm = server.connect()?;
    let mut client = server.connect()?;
    let root = wm.c.setup().unwrap().screens[0].root;
    let owner = window(&mut client, root)?;
    let requestor = window(&mut wm, root)?;
    let seq = wm.c.intern_atom(b"CLIPBOARD", false)?;
    let selection = wm.reply(seq, |r| Ok(r.id()))?;
    for (name, version) in [(b"Composite".as_slice(), (0, 4)), (b"XFIXES", (1, 0))] {
        let seq = wm.c.query_extension(name)?;
        let ext = wm.reply(seq, |r| Ok(r.extension().expect("required Xvfb extension")))?;
        let seq = wm.c.extension_version(ext, version.0, version.1)?;
        wm.reply(seq, |r| {
            assert!(r.id() >= version.0);
            Ok(())
        })?;
        if name == b"Composite" {
            wm.c.composite_redirect_subwindows(ext, root, true)?;
        } else {
            wm.c.xfixes_select_selection_input(ext, requestor, selection, 7)?;
        }
    }
    sync(&mut wm)?;
    client.c.set_selection_owner(owner, selection, 0)?;
    client.c.flush()?;
    wait_for(
        &mut wm,
        |e| matches!(e,Event::SelectionOwner{window,owner:o,selection:s,subtype:0,..} if window==requestor && o==owner && s==selection),
    )?;
    let seq = wm.c.get_selection_owner(selection)?;
    assert_eq!(wm.reply(seq, |r| Ok(r.id()))?, owner);
    let target = 31;
    let property = selection;
    wm.c.convert_selection(requestor, selection, target, property, 0)?;
    wm.c.flush()?;
    let Event::SelectionRequest {
        time,
        owner: o,
        requestor: r,
        selection: s,
        target: t,
        property: p,
    } = client.event()?
    else {
        panic!("expected SelectionRequest")
    };
    assert_eq!(
        (o, r, s, t, p),
        (owner, requestor, selection, target, property)
    );
    client.c.change_property(r, p, t, 8, b"clipboard text")?;
    client.c.selection_notify(r, s, t, p, time)?;
    client.c.flush()?;
    wait_for(
        &mut wm,
        |e| matches!(e,Event::SelectionNotify{requestor:r,selection:s,target:t,property:p,..} if (r,s,t,p)==(requestor,selection,target,property)),
    )?;
    let seq =
        wm.c.get_property(requestor, property, target, 0, 100, true)?;
    wm.reply(seq, |r| {
        let p = r.property()?;
        assert_eq!(
            (p.kind, p.format, p.data),
            (target, 8, b"clipboard text".as_slice())
        );
        Ok(())
    })?;
    wm.c.set_selection_owner(requestor, selection, 0)?;
    wm.c.flush()?;
    wait_for(
        &mut client,
        |e| matches!(e,Event::SelectionClear{owner:o,selection:s,..} if o==owner && s==selection),
    )?;
    Ok(())
}
