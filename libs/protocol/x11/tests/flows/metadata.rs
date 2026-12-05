use crate::support::{
    ATOM_ATOM, ATOM_CARDINAL, ATOM_WINDOW, Server, root_window, set_words, sync, window,
};

use std::io;
use stilra_x11::wm::{Atoms, Metadata};

/// WM_NORMAL_HINTS words: flags, four unused, min, max, increment, aspects,
/// base size and gravity.
const NORMAL_HINTS_WORDS: [u32; 18] = [
    100, 1, 2, 3, 4, 50, 45, 700, 600, 4, 8, 1, 2, 3, 4, 12, 16, 5,
];

/// WM_HINTS words: flags, input, initial state, icon pixmap, icon window,
/// icon position, icon mask and window group.
const WM_HINTS_WORDS: [u32; 9] = [127, 1, 3, 4, 5, 6, 7, 8, 9];

const PID: u32 = 31337;

/// One property written by the client: atom, type and 32-bit values.
struct TestProperty<'a> {
    atom: u32,
    kind: u32,
    values: &'a [u32],
}

pub(crate) fn run(server: &Server) -> io::Result<()> {
    let mut wm = server.connect()?;
    let mut client = server.connect()?;
    let root = root_window(&wm);
    let a = wm.atoms()?;
    let w = window(&mut client, root)?;
    let properties = [
        TestProperty {
            atom: a.hints,
            kind: a.hints,
            values: &WM_HINTS_WORDS,
        },
        TestProperty {
            atom: a.normal_hints,
            kind: a.size_hints,
            values: &NORMAL_HINTS_WORDS,
        },
        TestProperty {
            atom: a.transient,
            kind: ATOM_WINDOW,
            values: &[root],
        },
        TestProperty {
            atom: a.window_type,
            kind: ATOM_ATOM,
            values: &[a.fullscreen, a.check],
        },
        TestProperty {
            atom: a.pid,
            kind: ATOM_CARDINAL,
            values: &[PID],
        },
        TestProperty {
            atom: a.motif,
            kind: a.motif,
            values: &[15, 2, 3, u32::MAX, 5],
        },
        TestProperty {
            atom: a.protocols,
            kind: ATOM_ATOM,
            values: &[a.take_focus, a.delete],
        },
    ];

    for property in &properties {
        set_words(
            &mut client,
            w,
            property.atom,
            property.kind,
            property.values,
        )?;
    }

    sync(&mut client)?;

    for property in &properties {
        let atom = property.atom;
        let sequence = a.read(&mut wm.c, w, atom)?;

        wm.reply(sequence, |reply| {
            let metadata = a.metadata(atom, &reply.property()?).unwrap();
            assert_metadata(&a, atom, metadata, root);

            Ok(())
        })?;
    }

    let sequence = wm.c.get_atom_name(a.normal_hints)?;

    wm.reply(sequence, |reply| {
        assert_eq!(reply.atom_name()?, b"WM_NORMAL_HINTS");

        Ok(())
    })
}

/// Checks that `metadata` decoded from `atom` holds the values the flow wrote.
fn assert_metadata(atoms: &Atoms, atom: u32, metadata: Metadata<'_>, root: u32) {
    let a = atoms;

    match metadata {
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
        Metadata::TransientFor(parent) if atom == a.transient => assert_eq!(parent, root),
        Metadata::Pid(PID) if atom == a.pid => {}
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
    }
}
