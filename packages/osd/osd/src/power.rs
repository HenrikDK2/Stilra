//! Power menu: a fullscreen overlay with lock, log out, suspend, restart and power off.
//! Destructive items ask for confirmation. Esc, a click outside the card or losing the
//! surface closes it; choosing an item closes it first, then runs the action.

mod actions;
mod layout;
mod menu;
mod paint;

use crate::app::{App, Result, Window};
use layout::Layout;
use menu::{Menu, Outcome};
use std::os::fd::AsFd;

use stilra_sys::{event::Signals, peercred};
use stilra_ui::{Look, Text};
use stilra_wlclient::{
    ClientWait, Poll, Size, Wake,
    layer::{Anchor, KeyboardInteractivity},
    monotonic_ns, seat,
};

const TOKEN_TERMINATION: u64 = 2;

pub fn run() -> Result<()> {
    let (item, compositor) = choose()?;

    match item {
        Some(item) => actions::run(item, compositor).map_err(Into::into),
        None => Ok(()),
    }
}

/// Shows the menu until it ends. Returns the chosen item and the compositor's pid.
fn choose() -> Result<(Option<menu::Item>, Option<u32>)> {
    let signals = Signals::new()?;
    let (source, mut app) = App::connect(true)?;
    let compositor = peercred::peer_credentials(source.as_fd())
        .ok()
        .map(|peer| peer.pid);
    let queue = source.handle();
    let look = Look::load();
    let mut text = Text::from_look(&look);
    let mut menu = Menu::new();
    let mut wait = ClientWait::new(source, Poll::new()?)?;

    app.open(
        &queue,
        &Window {
            namespace: "osd-power",
            anchor: Anchor::all(),
            size: Size::default(),
            bottom_margin: 0,
            keyboard: KeyboardInteractivity::Exclusive,
            passthrough: false,
        },
    );

    wait.poll()
        .watch(signals.termination.as_fd(), TOKEN_TERMINATION)?;

    while menu.outcome == Outcome::Open && !app.closed {
        wait.dispatch_pending(&mut app)?;

        let layout = Layout::new(app.size.width as i32, app.size.height as i32);

        for input in app.take_input() {
            menu.handle(input, &layout);
        }

        // An ended menu must not wait for another event.
        if menu.outcome != Outcome::Open {
            break;
        }

        if menu.dirty && menu.outcome == Outcome::Open {
            let theme = &look.theme;
            let drawn = app.draw(&queue, |painter, _| {
                paint::paint(painter, &mut text, theme, &menu, &layout);
            })?;
            menu.dirty = !drawn;
        }

        match wait.next(app.seat.next_repeat(), false)? {
            Wake::Dispatch => continue,
            Wake::External(TOKEN_TERMINATION) | Wake::Disconnected(_) => break,
            Wake::Deadline => seat::dispatch_repeats(&mut app, monotonic_ns()),
            _ => unreachable!(),
        }
    }

    match menu.outcome {
        Outcome::Run(item) => Ok((Some(item), compositor)),
        _ => Ok((None, compositor)),
    }
}
