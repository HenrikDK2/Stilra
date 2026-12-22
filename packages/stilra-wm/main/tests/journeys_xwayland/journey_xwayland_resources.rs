//! What a user loads with `xrdb` outlives a change of the output scale.

use crate::xwayland::{serve_until, x_client};

use std::sync::{Arc, Mutex, mpsc};
use stilra_fakes::x11::X;
use stilra_journey::{Meta, Options};

const XWAYLAND_RESOURCES: Meta = Meta {
    name: "xwayland_resources",
    risk: "a new output scale throws away the X resources the user loaded with xrdb",
    doc: "docs/usage/display.md#scale",
    paths: &["packages/stilra-wm/xwayland/src"],
    replaces: "",
    ..Meta::DEFAULT
};

const RESOURCE_MANAGER: u32 = 23;
const STRING: u32 = 31;
const USER: &str = "XTerm*background:\tblack\n";

/// Merges [`USER`] as `xrdb -merge` does, then reports the resources on each request.
fn client(mut x: X, next: mpsc::Receiver<()>, seen: Arc<Mutex<String>>) {
    let root = x.root;
    let read = |x: &mut X| {
        let value = x.property_value(root, RESOURCE_MANAGER, false).unwrap();
        String::from_utf8(value.unwrap_or_default().1).unwrap()
    };
    let merged = format!("{USER}{}", read(&mut x));
    x.property(root, RESOURCE_MANAGER, STRING, 8, merged.as_bytes())
        .unwrap();
    while next.recv().is_ok() {
        *seen.lock().unwrap() = read(&mut x);
    }
}

fn config(scale: u32) -> String {
    format!("output {{\n scale = {scale}\n xwayland-scale = native\n}}\n")
}

#[test]
fn xwayland_resources() {
    let options = Options {
        config: config(1),
        ..Options::default()
    };
    stilra_journey::run(&XWAYLAND_RESOURCES, options, |journey| {
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let (next, requests) = mpsc::channel();
        let seen = Arc::new(Mutex::new(String::new()));
        let report = seen.clone();
        x_client(&display, move |x| client(x, requests, report));
        let shows = |journey: &mut _, what: &str, dpi: &str| {
            serve_until(journey, what, |_| {
                let _ = next.send(());
                let seen = seen.lock().unwrap();
                seen.contains(USER) && seen.contains(&format!("Xft.dpi:\t{dpi}\n"))
            });
        };
        shows(journey, "the resources at scale 1", "96");
        assert_eq!(journey.configure(&config(2)), Vec::<String>::new());
        shows(journey, "the user's resources beside the new scale", "192");
    });
}

stilra_journey::catalog!(XWAYLAND_RESOURCES);
