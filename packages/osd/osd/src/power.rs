//! Power menu: a fullscreen overlay with lock, log out, suspend, restart and power off.
//! Destructive items ask for confirmation. Esc, a click outside the card or losing the
//! surface closes it; choosing an item closes it first, then runs the action.

mod actions;
mod layout;
mod menu;
mod paint;

use crate::app::{App, Result};
use layout::Layout;
use menu::{Menu, Outcome};
use std::{ops::ControlFlow, os::fd::AsFd};

use stilra_app::Runtime;
use stilra_sys::{event::Signals, peercred};
use stilra_ui::{Look, Text};
use stilra_wlclient::{
    LayerSurface,
    layer::{Anchor, KeyboardInteractivity, Layer},
    monotonic_ns, seat,
};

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
    let role = LayerSurface::builder(Layer::Overlay)
        .namespace("osd-power")
        .anchor(Anchor::all())
        .exclusive_zone(-1)
        .keyboard(KeyboardInteractivity::Exclusive);
    let (source, mut app) = App::connect(role, true)?;
    let compositor = peercred::peer_credentials(source.as_fd())
        .ok()
        .map(|peer| peer.pid);
    let look = Look::load();
    let mut text = Text::from_look(&look);
    let mut menu = Menu::new();
    let mut runtime = Runtime::new(source)?;
    runtime.on_readable(&signals.termination, |_, _| Ok(false))?;
    runtime.run_until(&mut app, |app| {
        if app.closed {
            return Ok(ControlFlow::Break(()));
        }

        seat::dispatch_repeats(app, monotonic_ns());
        let size = app.size();
        let layout = Layout::new(size.width as i32, size.height as i32);

        for input in app.take_input() {
            menu.handle(input, &layout);
        }

        if menu.outcome != Outcome::Open {
            return Ok(ControlFlow::Break(()));
        }

        if std::mem::take(&mut menu.dirty) {
            app.invalidate();
        }

        app.draw(|painter, _| paint::paint(painter, &mut text, &look.theme, &menu, &layout))?;
        Ok(ControlFlow::Continue(app.seat.next_repeat()))
    })?;

    match menu.outcome {
        Outcome::Run(item) => Ok((Some(item), compositor)),
        _ => Ok((None, compositor)),
    }
}
