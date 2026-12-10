//! Stand-in for the windows that terminals, dialogs and browsers put on screen: one xdg
//! toplevel with an app id and title and a solid shm buffer, on `stilra-wlclient`.
//!
//! `stilra-fakes wl-window APP_ID [--title T] [--size WxH] [--color RRGGBB]` prints `mapped`
//! after the first buffer commit and runs until the compositor closes the window. It proves the
//! compositor side of "a client with this app id and size mapped": tiling, focus, dock
//! indicators, close. It has no toolkit, text input or terminal, so cases that type into or
//! read from the real program stay in the full suite.

use std::io;
use stilra_wlclient::wayland_client::protocol::wl_shm::Format;
use stilra_wlclient::xdg::Configure;
use stilra_wlclient::{Size, SlotRing, Source, Window, XdgHandler};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub app_id: String,
    pub title: String,
    pub size: Size,
    /// 0xRRGGBB
    pub color: u32,
}

impl Options {
    /// Parses `APP_ID` and the flags; unknown flags are errors.
    pub fn parse(arguments: &[String]) -> io::Result<Self> {
        let bad = |text: &str| io::Error::other(text.to_string());
        let [app_id, flags @ ..] = arguments else {
            return Err(bad(
                "usage: wl-window APP_ID [--title T] [--size WxH] [--color RRGGBB]",
            ));
        };

        let mut options = Self {
            app_id: app_id.clone(),
            title: app_id.clone(),
            size: Size {
                width: 300,
                height: 200,
            },
            color: 0x808080,
        };

        let mut flags = flags.iter();

        while let Some(flag) = flags.next() {
            let value = flags.next().ok_or_else(|| bad("flag without value"))?;

            match flag.as_str() {
                "--title" => options.title = value.clone(),
                "--size" => {
                    let (width, height) = value.split_once('x').ok_or_else(|| bad("size"))?;
                    options.size = Size {
                        width: width.parse().map_err(|_| bad("width"))?,
                        height: height.parse().map_err(|_| bad("height"))?,
                    };
                }
                "--color" => {
                    options.color = u32::from_str_radix(value, 16).map_err(|_| bad("color"))?;
                }
                _ => return Err(bad("unknown flag")),
            }
        }

        Ok(options)
    }
}

#[derive(Default)]
struct App {
    configure: Option<Configure>,
    closed: bool,
}

impl XdgHandler for App {
    type Key = ();

    fn xdg_configure(&mut self, _: (), configure: Configure) {
        self.configure = Some(configure);
    }

    fn xdg_close(&mut self, _: ()) {
        self.closed = true;
    }
}

stilra_wlclient::delegate_core!(App);
stilra_wlclient::delegate_registry!(App);
stilra_wlclient::delegate_xdg!(App);

fn fail(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

/// Maps the window, calls `mapped`, then blocks until the compositor closes it.
pub fn run(options: &Options, mapped: impl FnOnce()) -> io::Result<()> {
    let (mut source, globals) = Source::<App>::connect().map_err(fail)?;
    let queue = source.handle();
    let compositor = globals.bind(&queue, 4).map_err(fail)?;
    let wm_base = globals.bind(&queue, 1).map_err(fail)?;
    let shm = globals.bind(&queue, 1).map_err(fail)?;
    let window = Window::builder()
        .app_id(&options.app_id)
        .title(&options.title)
        .build(&compositor, &wm_base, &queue, ());
    let mut app = App::default();

    while app.configure.is_none() {
        source.blocking_dispatch(&mut app).map_err(fail)?;
    }

    // The compositor's size wins; it is empty when the client may choose.
    let configured = app
        .configure
        .map(|configure| configure.size)
        .unwrap_or_default();
    let size = if configured.width == 0 || configured.height == 0 {
        options.size
    } else {
        configured
    };
    let mut ring = SlotRing::<()>::new(Format::Xrgb8888);
    let slot = ring
        .acquire(&shm, &queue, size)
        .map_err(fail)?
        .ok_or_else(|| fail("no buffer slot"))?;
    slot.memory()
        .copy_pixels(0, &vec![0xff00_0000 | options.color; size.area()]);
    slot.attach(window.surface());
    window.surface().commit();
    source.roundtrip(&mut app).map_err(fail)?;
    mapped();

    while !app.closed {
        source.blocking_dispatch(&mut app).map_err(fail)?;
    }

    Ok(())
}
