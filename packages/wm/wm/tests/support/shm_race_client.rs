//! `shm-race-<case>`: a tiled SHM toplevel whose full-damage commits are large
//! enough to copy off the compositor's event loop (`state/shm_copy.rs`), raced by
//! the client while a copy runs. Prints `race ready <w> <h>` once two commits are
//! shown (the second goes to the texture), runs the case, then prints
//! `race done <case> <detail>` and exits.
//!
//! Cases: `burst` commits six buffers (slots 2-4 twice) back to back, each with a frame callback
//! and presentation feedback (detail: feedback per commit, `p` presented, `d`
//! discarded; the screen ends at gray 200); `destroy-buffer` destroys the
//! committed buffer and its pool at once, then commits another buffer of that pool
//! (gray 160); `resize` grows the pool right after a commit and commits a buffer in
//! the new part (gray 220); `truncate` truncates the pool to zero right after a
//! commit (detail `error` when the compositor rejected the buffer, else `alive`);
//! `destroy-surface` maps and commits eight more windows, destroying each right
//! after its commit.
use super::*;
use std::os::unix::fs::FileExt;
use wayland_client::globals::GlobalList;
use wayland_protocols::wp::presentation_time::client::{
    wp_presentation, wp_presentation_feedback as feedback,
};

type Error = Box<dyn std::error::Error>;
type Queue = wayland_client::EventQueue<Race>;

/// Gray level of each pool slot; slots 2-4 are the burst.
const GRAYS: [u8; 5] = [60, 100, 120, 160, 200];
const GROWN_GRAY: u8 = 220;
/// Commits of the burst: more than one copy can run or queue, so one is superseded.
const BURST: usize = 6;

#[derive(Default)]
struct Race {
    size: Option<(i32, i32)>,
    configured: bool,
    frames: usize,
    /// Presentation feedback by commit: `p` presented, `d` discarded.
    outcomes: Vec<Option<char>>,
}

delegate_noop!(Race: ignore wl_compositor::WlCompositor);
delegate_noop!(Race: ignore wl_surface::WlSurface);
delegate_noop!(Race: ignore wl_shm::WlShm);
delegate_noop!(Race: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Race: ignore wl_buffer::WlBuffer);
delegate_noop!(Race: ignore wp_presentation::WpPresentation);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Race {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Race {
    fn event(
        _: &mut Self,
        base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            base.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Race {
    fn event(
        state: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            state.configured = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Race {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure { width, height, .. } = event
            && width > 0
            && height > 0
            && state.size.is_none()
        {
            state.size = Some((width, height));
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for Race {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.frames += 1;
        }
    }
}

impl Dispatch<feedback::WpPresentationFeedback, usize> for Race {
    fn event(
        state: &mut Self,
        _: &feedback::WpPresentationFeedback,
        event: feedback::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let outcome = match event {
            feedback::Event::Presented { .. } => 'p',
            feedback::Event::Discarded => 'd',
            _ => return,
        };

        state.outcomes[*index] = Some(outcome);
    }
}

/// The objects one window commits with.
struct Window {
    surface: wl_surface::WlSurface,
    xdg: xdg_surface::XdgSurface,
    toplevel: xdg_toplevel::XdgToplevel,
}

impl Window {
    fn map(globals: &GlobalList, queue: &mut Queue, race: &mut Race) -> Result<Self, Error> {
        let q = &queue.handle();
        let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
        let base: xdg_wm_base::XdgWmBase = globals.bind(q, 1..=1, ())?;
        let surface = compositor.create_surface(q, ());
        let xdg = base.get_xdg_surface(&surface, q, ());
        let toplevel = xdg.get_toplevel(q, ());
        race.configured = false;
        surface.commit();

        while !race.configured {
            queue.blocking_dispatch(race)?;
        }

        Ok(Self {
            surface,
            xdg,
            toplevel,
        })
    }

    /// Attaches `buffer` with full damage and a frame callback, and commits.
    fn commit(&self, queue: &QueueHandle<Race>, buffer: &wl_buffer::WlBuffer, size: (i32, i32)) {
        self.surface.attach(Some(buffer), 0, 0);
        self.surface.damage_buffer(0, 0, size.0, size.1);
        self.surface.frame(queue, ());
        self.surface.commit();
    }

    fn destroy(self) {
        self.toplevel.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

fn frames(queue: &mut Queue, race: &mut Race, count: usize) -> Result<(), Error> {
    while race.frames < count {
        queue.blocking_dispatch(race)?;
    }

    Ok(())
}

pub(super) fn run(mode: &str) -> Result<(), Error> {
    let case = mode.trim_start_matches("shm-race-");
    let (_conn, globals, mut queue) = harness::connect::<Race>()?;
    let q = &queue.handle();
    let race = &mut Race::default();
    let window = Window::map(&globals, &mut queue, race)?;
    let size = race.size.unwrap_or((1024, 768));
    let slot = (size.0 * size.1 * 4) as usize;
    let file = harness::shm_file(slot * GRAYS.len())?;

    for (index, gray) in GRAYS.iter().enumerate() {
        file.write_all_at(&vec![*gray; slot], (index * slot) as u64)?;
    }

    let shm: wl_shm::WlShm = globals.bind(q, 1..=1, ())?;
    let pool = shm.create_pool(file.as_fd(), (slot * GRAYS.len()) as i32, q, ());
    let buffer = |index: usize| {
        let format = wl_shm::Format::Xrgb8888;
        let offset = (index * slot) as i32;
        pool.create_buffer(offset, size.0, size.1, size.0 * 4, format, q, ())
    };

    let buffers: Vec<_> = (0..GRAYS.len()).map(buffer).collect();

    // The second commit finds the texture the first one made: it copies off the loop.
    window.commit(q, &buffers[0], size);
    frames(&mut queue, race, 1)?;
    window.commit(q, &buffers[1], size);
    frames(&mut queue, race, 2)?;
    eprintln!("race ready {} {}", size.0, size.1);

    let detail = match case {
        "burst" => burst(&globals, &mut queue, race, &window, &buffers, size)?,
        "destroy-buffer" => {
            window.commit(q, &buffers[2], size);
            buffers[2].destroy();
            pool.destroy();
            window.commit(q, &buffers[3], size);
            frames(&mut queue, race, 4)?;
            String::new()
        }
        "resize" => {
            window.commit(q, &buffers[2], size);
            let end = slot * GRAYS.len();
            file.set_len((end + slot) as u64)?;
            file.write_all_at(&vec![GROWN_GRAY; slot], end as u64)?;
            pool.resize((end + slot) as i32);
            let grown = pool.create_buffer(
                end as i32,
                size.0,
                size.1,
                size.0 * 4,
                wl_shm::Format::Xrgb8888,
                q,
                (),
            );
            window.commit(q, &grown, size);
            frames(&mut queue, race, 4)?;
            String::new()
        }
        "truncate" => {
            window.commit(q, &buffers[2], size);
            file.set_len(0)?;
            let outcome = frames(&mut queue, race, 3).and_then(|()| Ok(queue.roundtrip(race)?));

            if outcome.is_err() { "error" } else { "alive" }.into()
        }
        "destroy-surface" => {
            window.destroy();
            churn(&globals, &mut queue, race, &buffers[2], size)?;
            String::new()
        }
        _ => return Err(format!("unknown shm race case {case}").into()),
    };

    eprintln!("race done {case} {detail}");
    // Stay mapped until the flow checked the screen.
    std::io::stdin().read_line(&mut String::new())?;

    Ok(())
}

/// Six commits back to back while the first copy runs; waits for every callback
/// and feedback.
fn burst(
    globals: &GlobalList,
    queue: &mut Queue,
    race: &mut Race,
    window: &Window,
    buffers: &[wl_buffer::WlBuffer],
    size: (i32, i32),
) -> Result<String, Error> {
    let q = &queue.handle();
    let presentation: wp_presentation::WpPresentation = globals.bind(q, 1..=1, ())?;
    race.outcomes = vec![None; BURST];

    for (index, buffer) in buffers[2..].iter().cycle().take(BURST).enumerate() {
        presentation.feedback(&window.surface, q, index);
        window.commit(q, buffer, size);
    }

    frames(queue, race, 2 + BURST)?;

    while race.outcomes.iter().any(Option::is_none) {
        queue.blocking_dispatch(race)?;
    }

    Ok(race.outcomes.iter().flatten().collect())
}

/// Maps windows and destroys each right after a large commit.
fn churn(
    globals: &GlobalList,
    queue: &mut Queue,
    race: &mut Race,
    buffer: &wl_buffer::WlBuffer,
    size: (i32, i32),
) -> Result<(), Error> {
    for _ in 0..8 {
        let window = Window::map(globals, queue, race)?;
        let q = &queue.handle();
        // The first commit makes the texture; the second copies off the loop.
        window.commit(q, buffer, size);
        frames(queue, race, race.frames + 1)?;
        window.commit(q, buffer, size);
        window.destroy();
        queue.roundtrip(race)?;
    }

    Ok(())
}
