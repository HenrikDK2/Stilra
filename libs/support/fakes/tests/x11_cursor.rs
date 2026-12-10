//! The cursor and DRI3 clients against the scripted X server.

use stilra_fakes::x11_clients as clients;
use support::*;

mod support;

#[test]
fn cursor_window_shows_an_arrow_with_a_hand_child() {
    let server = serve(&[], vec![]);
    let queue = fifo();
    let path = queue.clone();
    let requests = run(server, &queue, 1, move |x| {
        clients::cursor(x, "journey-cursor", &path, false).expect("cursor");
    });
    let glyphs: Vec<(u32, u16, u16)> = requests
        .iter()
        .filter(|r| r.0 == 94)
        .map(|r| {
            (
                word(&r.2, 0),
                u16::from_le_bytes([r.2[12], r.2[13]]),
                u16::from_le_bytes([r.2[14], r.2[15]]),
            )
        })
        .collect();

    assert_eq!(glyphs.len(), 2);
    assert_eq!((glyphs[0].1, glyphs[0].2), (60, 61), "hand2 and its mask");
    assert_eq!(
        (glyphs[1].1, glyphs[1].2),
        (68, 69),
        "left_ptr and its mask"
    );
    let (hand, arrow) = (glyphs[0].0, glyphs[1].0);
    let change = requests
        .iter()
        .find(|r| r.0 == 2)
        .expect("ChangeWindowAttributes");
    assert_eq!((word(&change.2, 4), word(&change.2, 8)), (0x4000, arrow));
    let creates: Vec<_> = requests.iter().filter(|r| r.0 == 1).collect();
    let child = creates[1];
    assert_eq!(
        word(&child.2, 4),
        word(&creates[0].2, 0),
        "child of the window"
    );
    assert_eq!(u16::from_le_bytes([child.2[12], child.2[13]]), 150);
    assert_eq!(word(&child.2, 24), 0x4002, "background and cursor");
    assert_eq!((word(&child.2, 28), word(&child.2, 32)), (0xFF0000, hand));
    let maps: Vec<_> = requests
        .iter()
        .filter(|r| r.0 == 8)
        .map(|r| word(&r.2, 0))
        .collect();
    assert_eq!(
        maps,
        [word(&creates[0].2, 0), word(&child.2, 0)],
        "parent maps first"
    );
}

#[test]
fn bare_cursor_window_defines_no_cursor() {
    let server = serve(&[], vec![]);
    let queue = fifo();
    let path = queue.clone();
    let requests = run(server, &queue, 1, move |x| {
        clients::cursor(x, "journey-cursor", &path, true).expect("cursor");
    });

    assert!(
        !requests.iter().any(|r| r.0 == 94 || r.0 == 2),
        "no cursor of its own"
    );
    let create = requests.iter().find(|r| r.0 == 1).expect("CreateWindow");
    assert_eq!(word(&create.2, 28), 0x00FF00, "green");
}

#[test]
fn dri3_result_follows_the_extension_query() {
    for (extensions, expected) in [(&["DRI3"][..], "dri3=1\n"), (&[][..], "dri3=0\n")] {
        let server = serve(extensions, vec![]);
        let queue = fifo();
        let path = queue.clone();
        let result = unique("result");
        let target = result.clone();
        let requests = run(server, &queue, 1, move |x| {
            clients::dri3(x, "journey-dri3", &path, &target).expect("dri3");
        });

        assert_eq!(std::fs::read_to_string(&result).expect("result"), expected);
        let create = requests.iter().find(|r| r.0 == 1).expect("CreateWindow");
        assert_eq!(word(&create.2, 28), 0x0000FF, "blue");
    }
}
