//! Power menu: a fullscreen overlay with lock, log out, suspend, restart and power off.
//! Destructive items ask for confirmation. Esc, a click outside the card or losing the
//! surface closes it; choosing an item closes it first, then runs the action.

mod actions;
mod layout;
mod menu;
mod paint;

use layout::Layout;
use menu::{Menu, Outcome};
use std::ops::ControlFlow;
use stilra_app::overlay::{Overlay, Result};

pub fn run() -> Result<()> {
    let (item, compositor) = choose()?;

    match item {
        Some(item) => actions::run(item, compositor).map_err(Into::into),
        None => Ok(()),
    }
}

/// Return the chosen action and the peer serving this menu.
fn choose() -> Result<(
    Option<menu::Item>,
    Option<stilra_sys::peercred::PeerProcess>,
)> {
    let mut menu = Menu::new();
    let compositor = Overlay::menu("osd-power")
        .background(|theme| theme.overlay_scrim)
        .bounds(|size| {
            let layout = Layout::new(size.width as i32, size.height as i32);
            let confirm = layout.card(menu::View::Confirm(menu::Item::PowerOff));

            layout.card(menu::View::List).union(confirm).inset(-8)
        })
        .run(
            &mut menu,
            |size| Layout::new(size.width as i32, size.height as i32),
            (Menu::handle, Menu::hit),
            |menu| {
                if menu.outcome == Outcome::Open {
                    ControlFlow::Continue(std::mem::take(&mut menu.dirty))
                } else {
                    ControlFlow::Break(())
                }
            },
            paint::paint,
        )?;

    match menu.outcome {
        Outcome::Run(item) => Ok((Some(item), compositor)),
        _ => Ok((None, compositor)),
    }
}
