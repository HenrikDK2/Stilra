//! What X programs learn of the monitors: where each one is and which is the primary one.

use crate::xwayland::{serve_until, x_client};

use std::sync::{Arc, Mutex, mpsc};
use stilra_fakes::x11::X;
use stilra_journey::{Journey, Meta, Options};

const XWAYLAND_MONITORS: Meta = Meta {
    name: "xwayland_monitors",
    risk: "a game or another X11 program opens on the wrong monitor, or on one that is gone",
    doc: "docs/usage/monitors.md#primary-monitor",
    paths: &["packages/stilra-wm/xwayland/src", "libs/protocol/x11/src"],
    replaces: "",
    ..Meta::DEFAULT
};

const RANDR_OUTPUT_INFO: u8 = 9;
const RANDR_CRTC_INFO: u8 = 20;
const RANDR_RESOURCES: u8 = 25;
const RANDR_PRIMARY: u8 = 31;

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn half(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

/// The reply of RANDR request `minor` with `words`.
fn ask(x: &mut X, opcode: u8, minor: u8, words: &[u32]) -> Vec<u8> {
    let body: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    x.request(opcode, minor, &body).unwrap();
    let (head, rest) = x.whole_reply().unwrap();
    [&head[..], &rest].concat()
}

/// Each monitor as `NAME x,y`, the primary one with a star, from the left.
fn monitors(x: &mut X, opcode: u8) -> Vec<String> {
    let root = x.root;
    let resources = ask(x, opcode, RANDR_RESOURCES, &[root]);
    let primary = word(&ask(x, opcode, RANDR_PRIMARY, &[root]), 8);
    let (crtcs, outputs) = (half(&resources, 16), half(&resources, 18));
    let mut found: Vec<_> = (0..outputs)
        .map(|index| word(&resources, 32 + 4 * (crtcs + index)))
        .filter_map(|output| {
            let info = ask(x, opcode, RANDR_OUTPUT_INFO, &[output, 0]);
            let crtc = word(&info, 12);
            let lists = half(&info, 26) + half(&info, 28) + half(&info, 32);
            let name = &info[36 + 4 * lists..][..half(&info, 34)];
            let name = String::from_utf8(name.to_vec()).unwrap();
            let place = (crtc != 0).then(|| ask(x, opcode, RANDR_CRTC_INFO, &[crtc, 0]))?;
            let star = if output == primary { "*" } else { "" };
            Some((half(&place, 12), half(&place, 14), format!("{name}{star}")))
        })
        .collect();
    found.sort();
    found
        .into_iter()
        .map(|(x, y, name)| format!("{name} {x},{y}"))
        .collect()
}

#[test]
fn xwayland_monitors() {
    let options = Options {
        size: (800, 600),
        outputs: 2,
        ..Options::default()
    };
    stilra_journey::run(&XWAYLAND_MONITORS, options, |journey: &mut Journey| {
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let (next, requests) = mpsc::channel::<()>();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let report = seen.clone();
        x_client(&display, move |mut x| {
            let (present, opcode) = x.extension("RANDR").unwrap();
            assert!(present);
            while requests.recv().is_ok() {
                *report.lock().unwrap() = monitors(&mut x, opcode);
            }
        });
        let shows = |journey: &mut Journey, what: &str, wanted: &[&str]| {
            serve_until(journey, what, |_| {
                let _ = next.send(());
                *seen.lock().unwrap() == wanted
            });
        };

        shows(journey, "both monitors", &["WM-1* 0,0", "WM-2 800,0"]);
        journey.ctl("output primary WM-2").expect("a new primary");
        shows(journey, "the new primary", &["WM-1 0,0", "WM-2* 800,0"]);
        journey.ctl("output off WM-2").expect("unplugged");
        shows(journey, "the one that is left", &["WM-1 0,0"]);
        journey.ctl("output on WM-2").expect("plugged in again");
        shows(journey, "the primary back", &["WM-1 0,0", "WM-2* 800,0"]);
    });
}

stilra_journey::catalog!(XWAYLAND_MONITORS);
