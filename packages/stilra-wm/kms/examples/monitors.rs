//! Lights every monitor of a card with a blank picture and follows plugging and
//! unplugging, on the same planning code as a session: `monitors CARD LOOKS`.
//!
//! It takes the display over. `nix/tests/monitors.nix` runs it in a guest whose virtual
//! card has several connectors.
use std::{os::fd::AsFd, path::PathBuf};
use stilra_sys::event::Poll;
use stilra_sys_display::drm::{self, Card};
use wm_kms::heads::{off, probe::Probe, routes::Route};
use wm_kms::plan::{FORMAT, Found, Options, Plan, Result, Wanted};

/// Token of [`Probe`]; the card has 0.
const PROBE: u64 = 1;

struct Lit {
    plan: Plan,
    route: Route,
}

/// The first picture of `plan`; its flip event carries the CRTC.
fn light(plan: Plan) -> Result<Lit> {
    let card = &plan.card.clone();
    let (width, height) = (plan.mode.hdisplay.into(), plan.mode.vdisplay.into());
    let dumb = card.create_dumb(width, height, 32)?;
    let framebuffer = card.add_fb2(drm::Framebuffer {
        width,
        height,
        pixel_format: FORMAT,
        handles: [dumb.handle(), 0, 0, 0],
        pitches: [dumb.pitch(), 0, 0, 0],
        ..Default::default()
    })?;
    let mode = card.mode_blob(&plan.mode)?;
    let mut request = card.atomic_request();

    for (object, key, id, value) in &plan.props {
        let value = match key.as_str() {
            "MODE_ID" => mode.into(),
            "FB_ID" if *object == plan.plane => framebuffer.into(),
            "CRTC_ID" if Some(*object) == plan.cursor => 0,
            _ => *value,
        };
        request.set(*object, &card.scalar_property(*id)?, value)?;
    }

    request.commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0)?;
    request.commit(
        drm::NONBLOCK | drm::PAGE_FLIP_EVENT | drm::ALLOW_MODESET,
        plan.crtc.into(),
    )?;
    let route = Route {
        connector: plan.connector,
        crtc: plan.crtc,
        pipe: plan.pipe,
        primary: plan.plane,
        cursor: plan.cursor,
        overlays: Vec::new(),
    };

    Ok(Lit { plan, route })
}

/// Lights what `found` lists and waits until each monitor shows its picture.
fn show(card: &Card, poll: &Poll, found: Found, lit: &mut Vec<Lit>) -> Result<()> {
    let mut dark = Vec::new();

    for plan in found.lit {
        dark.push(plan.crtc);
        lit.push(light(plan)?);
    }

    while !dark.is_empty() {
        poll.wait()?;

        for event in card.read_events(&mut [0; 4096])? {
            let event = event?;
            dark.retain(|crtc| u64::from(*crtc) != event.user_data);
        }
    }

    for refused in found.dark {
        println!("dark {}: {}", refused.name, refused.reason);
    }

    Ok(())
}

fn report(card: &Card, lit: &[Lit]) -> Result<()> {
    let crtcs: Vec<u32> = lit.iter().map(|monitor| monitor.plan.crtc).collect();

    for Lit { plan, .. } in lit {
        println!(
            "lit {} {}x{} pipe {}",
            plan.name, plan.mode.hdisplay, plan.mode.vdisplay, plan.pipe
        );
    }

    println!("strays {}", off::strays(card, &crtcs)?.len());
    println!("looked");
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut options = Options::default();
    options.card = Some(PathBuf::from(args.next().ok_or("expected a card node")?));
    let looks: u32 = args.next().ok_or("expected a number of looks")?.parse()?;

    let every = usize::MAX;
    let first = Wanted {
        held: &[],
        limit: every,
    };
    let found = Plan::discover_all(&options, &first, |path| Card::open(path, true))?
        .ok_or("no monitor connected")?;
    let card = found.lit[0].card.clone();
    let poll = Poll::new()?;
    let mut probe = Probe::new()?;
    poll.watch(card.as_fd(), 0)?;
    poll.watch(probe.as_fd(), PROBE)?;
    let mut lit = Vec::new();
    show(&card, &poll, found, &mut lit)?;
    report(&card, &lit)?;

    for _ in 0..looks {
        // The test changes the connectors, then sends a line.
        std::io::stdin().read_line(&mut String::new())?;
        probe.start(&card)?;

        while poll.wait()? != PROBE || !probe.finished()? {}

        let connected = |monitor: &Lit| {
            card.connector(monitor.plan.connector)
                .is_ok_and(|connector| connector.connection == 1)
        };
        let gone: Vec<u32> = lit
            .extract_if(.., |monitor| !connected(monitor))
            .map(|monitor| monitor.plan.crtc)
            .collect();

        if !gone.is_empty() {
            off::request(&card, &gone)?.commit(drm::ALLOW_MODESET, 0)?;
        }

        let held: Vec<Route> = lit.iter().map(|monitor| monitor.route.clone()).collect();
        let wanted = Wanted {
            held: &held,
            limit: every,
        };

        if let Some(found) = Plan::discover_all(&options, &wanted, |_| Ok(card.clone()))? {
            show(&card, &poll, found, &mut lit)?;
        }

        report(&card, &lit)?;
    }

    Ok(())
}
