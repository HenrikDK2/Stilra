use crate::support::{Server, set_words, sync, window};
use std::io;

pub(crate) fn run(server: &Server) -> io::Result<()> {
    use wm_x11::wm::Metadata;
    let mut wm = server.connect()?;
    let mut client = server.connect()?;
    let root = wm.c.setup().unwrap().screens[0].root;
    let a = wm.atoms()?;
    let w = window(&mut client, root)?;
    let sizes = [
        100, 1, 2, 3, 4, 50, 45, 700, 600, 4, 8, 1, 2, 3, 4, 12, 16, 5,
    ];
    let properties: &[(u32, u32, &[u32])] = &[
        (a.hints, a.hints, &[127, 1, 3, 4, 5, 6, 7, 8, 9]),
        (a.normal_hints, a.size_hints, &sizes),
        (a.transient, 33, &[root]),
        (a.window_type, 4, &[a.fullscreen, a.check]),
        (a.pid, 6, &[31337]),
        (a.motif, a.motif, &[15, 2, 3, u32::MAX, 5]),
        (a.protocols, 4, &[a.take_focus, a.delete]),
    ];
    for &(atom, kind, values) in properties {
        set_words(&mut client, w, atom, kind, values)?;
    }
    sync(&mut client)?;
    for &(atom, _, _) in properties {
        let seq = a.read(&mut wm.c, w, atom)?;
        wm.reply(seq, |r| {
            match a.metadata(atom, &r.property()?).unwrap() {
                Metadata::Hints {
                    flags: 127,
                    input: true,
                    initial_state: 3,
                    icon_pixmap: 4,
                    icon_window: 5,
                    icon_position: (6, 7),
                    icon_mask: 8,
                    window_group: Some(9),
                } if atom == a.hints => {}
                Metadata::NormalHints {
                    flags: 100,
                    minimum: (50, 45),
                    maximum: (700, 600),
                    increment: (4, 8),
                    min_aspect: (1, 2),
                    max_aspect: (3, 4),
                    base: Some((12, 16)),
                    gravity: Some(5),
                } if atom == a.normal_hints => {}
                Metadata::TransientFor(parent) if atom == a.transient => {
                    assert_eq!(parent, root)
                }
                Metadata::Pid(31337) if atom == a.pid => {}
                Metadata::WindowTypes(types) if atom == a.window_type => {
                    assert!(types.iter().eq([a.fullscreen, a.check]))
                }
                Metadata::Protocols(values) if atom == a.protocols => {
                    assert!(values.iter().eq([a.take_focus, a.delete]))
                }
                Metadata::MotifHints {
                    flags: 15,
                    functions: 2,
                    decorations: 3,
                    input_mode: -1,
                    status: 5,
                } if atom == a.motif => {}
                other => panic!("unexpected metadata for {atom}: {other:?}"),
            };
            Ok(())
        })?;
    }
    let seq = wm.c.get_atom_name(a.normal_hints)?;
    wm.reply(seq, |r| {
        assert_eq!(r.atom_name()?, b"WM_NORMAL_HINTS");
        Ok(())
    })
}
