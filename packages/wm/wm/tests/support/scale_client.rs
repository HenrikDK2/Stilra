//! Output scale clients. Every mode prints `output scale <n> logical <w>x<h>`
//! from `wl_output` and xdg-output first.
//!
//! `scale-fractional`: toplevel drawn at the exact physical size from
//! `wp_fractional_scale_v1` with a viewport, in alternating one-pixel columns
//! of gray 40 and 200; prints `fractional buffer <w>x<h> logical <w>x<h> scale <n>`
//! after each commit.
//! `scale-legacy`: toplevel drawn with scale-1 buffers at the logical size,
//! left half gray 50, right half 200; prints `legacy buffer <w>x<h>` and
//! `motion <x> <y>` (logical, two decimals) for pointer motion.
//! `scale-popup`: fractional toplevel (gray 95) with a 20x20 popup anchored at
//! 10,10 (gray 200); prints `popup configure <x> <y> <w> <h>` and `popup drawn`.
//! `scale-layer`: fractional top panel, 20 tall with exclusive zone 20 (gray
//! 255); prints `layer buffer <w>x<h>`.
use super::*;
use wayland_client::globals::GlobalList;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1 as fractional_manager;
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_manager_v1 as xdg_output_manager;

type Error = Box<dyn std::error::Error>;

/// Which surface a configure belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Window,
    Popup,
    Layer,
}

#[derive(Default)]
pub(super) struct Scaled {
    /// Latest unanswered configure: role, serial, logical size.
    pub(super) configure: Option<(Role, u32, i32, i32)>,
    /// Logical size from the latest `xdg_toplevel.configure`.
    pub(super) size: (i32, i32),
    /// Logical popup rect from `xdg_popup.configure`.
    pub(super) popup: Option<(i32, i32, i32, i32)>,
    /// Preferred scale in 120ths; 120 until the compositor says otherwise.
    pub(super) preferred: u32,
    pub(super) output_scale: i32,
    pub(super) logical_output: Option<(i32, i32)>,
}

/// One surface plus the buffer memory it draws into.
struct Canvas {
    surface: wl_surface::WlSurface,
    viewport: Option<wp_viewport::WpViewport>,
    /// Kept alive while the compositor may read the buffer.
    _file: Option<std::fs::File>,
}

impl Canvas {
    /// Draws `pattern` into a fresh `width` x `height` buffer and commits it,
    /// showing `logical` through the viewport when there is one.
    fn draw(
        &mut self,
        globals: &GlobalList,
        q: &QueueHandle<Scaled>,
        (width, height): (i32, i32),
        logical: (i32, i32),
        pattern: impl Fn(i32, i32) -> u8,
    ) -> Result<(), Error> {
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);

        for y in 0..height {
            for x in 0..width {
                let gray = pattern(x, y);
                pixels.extend([gray, gray, gray, 255]);
            }
        }

        let file = harness::shm_file(pixels.len())?;
        std::os::unix::fs::FileExt::write_all_at(&file, &pixels, 0)?;
        let format = wl_shm::Format::Xrgb8888;
        let buffer =
            harness::file_buffer(globals, q, &file, width as u32, height as u32, format)?;

        if let Some(viewport) = &self.viewport {
            viewport.set_destination(logical.0, logical.1);
        }

        self.surface.attach(Some(&buffer), 0, 0);
        self.surface.damage_buffer(0, 0, width, height);
        self.surface.commit();
        self._file = Some(file);

        Ok(())
    }
}

/// Physical size a fractional client renders for logical `size`.
fn physical((width, height): (i32, i32), preferred: u32) -> (i32, i32) {
    let scale = |value: i32| ((i64::from(value) * i64::from(preferred) + 60) / 120) as i32;
    (scale(width), scale(height))
}

pub(super) fn run(mode: &str) -> Result<(), Error> {
    let (_conn, globals, mut queue) = harness::connect::<Scaled>()?;
    let q = &queue.handle();
    let mut state = Scaled {
        preferred: 120,
        ..Scaled::default()
    };

    let output: wl_output::WlOutput = globals.bind(q, 2..=4, ())?;
    let outputs: xdg_output_manager::ZxdgOutputManagerV1 = globals.bind(q, 3..=3, ())?;
    outputs.get_xdg_output(&output, q, ());
    queue.roundtrip(&mut state)?;
    let (width, height) = state.logical_output.ok_or("no xdg-output size")?;
    eprintln!("output scale {} logical {width}x{height}", state.output_scale);

    let compositor: wl_compositor::WlCompositor = globals.bind(q, 4..=4, ())?;
    let viewporter: wp_viewporter::WpViewporter = globals.bind(q, 1..=1, ())?;
    let fractions: fractional_manager::WpFractionalScaleManagerV1 = globals.bind(q, 1..=1, ())?;
    let legacy = mode == "scale-legacy";

    if legacy {
        let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
        seat.get_pointer(q, ());
    }

    let surface = compositor.create_surface(q, ());
    let mut canvas = Canvas {
        viewport: (!legacy).then(|| viewporter.get_viewport(&surface, q, ())),
        surface,
        _file: None,
    };

    if !legacy {
        fractions.get_fractional_scale(&canvas.surface, q, ());
    }

    let base: xdg_wm_base::XdgWmBase = globals.bind(q, 1..=3, ())?;
    let mut window = None;
    let mut panel = None;

    if mode == "scale-layer" {
        let shell: shell::ZwlrLayerShellV1 = globals.bind(q, 1..=4, ())?;
        let layer = shell.get_layer_surface(
            &canvas.surface,
            None,
            shell::Layer::Top,
            "panel".into(),
            q,
            Role::Layer,
        );
        layer.set_anchor(layer::Anchor::Top | layer::Anchor::Left | layer::Anchor::Right);
        layer.set_size(0, 20);
        layer.set_exclusive_zone(20);
        panel = Some(layer);
    } else {
        let xdg = base.get_xdg_surface(&canvas.surface, q, Role::Window);
        xdg.get_toplevel(q, ());
        window = Some(xdg);
    }

    canvas.surface.commit();
    let mut popup = None;

    loop {
        queue.blocking_dispatch(&mut state)?;

        let Some((role, serial, width, height)) = state.configure.take() else {
            continue;
        };

        let logical = (width.max(1), height.max(1));
        let exact = physical(logical, state.preferred);

        match role {
            Role::Layer => {
                panel.as_ref().ok_or("no layer")?.ack_configure(serial);
                canvas.draw(&globals, q, exact, logical, |_, _| 255)?;
                eprintln!("layer buffer {}x{}", exact.0, exact.1);
            }
            Role::Window => {
                window.as_ref().ok_or("no window")?.ack_configure(serial);
                draw_window(mode, &mut canvas, &globals, q, logical, exact, state.preferred)?;

                if mode == "scale-popup" && popup.is_none() {
                    let xdg = window.as_ref().ok_or("no window")?;
                    popup = Some(open_popup(&compositor, &viewporter, &fractions, &base, xdg, q));
                }
            }
            Role::Popup => {
                let (xdg, canvas) = popup.as_mut().ok_or("no popup")?;
                xdg.ack_configure(serial);
                let (x, y, w, h) = state.popup.ok_or("no popup configure")?;
                eprintln!("popup configure {x} {y} {w} {h}");
                canvas.draw(&globals, q, physical((w, h), state.preferred), (w, h), |_, _| 200)?;
                eprintln!("popup drawn");
            }
        }
    }
}

fn draw_window(
    mode: &str,
    canvas: &mut Canvas,
    globals: &GlobalList,
    q: &QueueHandle<Scaled>,
    logical: (i32, i32),
    exact: (i32, i32),
    preferred: u32,
) -> Result<(), Error> {
    match mode {
        "scale-legacy" => {
            let half = logical.0 / 2;
            canvas.draw(globals, q, logical, logical, |x, _| if x < half { 50 } else { 200 })?;
            eprintln!("legacy buffer {}x{}", logical.0, logical.1);
        }
        "scale-popup" => canvas.draw(globals, q, exact, logical, |_, _| 95)?,
        _ => {
            canvas.draw(globals, q, exact, logical, |x, _| if x % 2 == 0 { 40 } else { 200 })?;
            eprintln!(
                "fractional buffer {}x{} logical {}x{} scale {preferred}",
                exact.0, exact.1, logical.0, logical.1
            );
        }
    }

    Ok(())
}

/// A 20x20 popup anchored at 10,10 of the window, drawn on configure.
fn open_popup(
    compositor: &wl_compositor::WlCompositor,
    viewporter: &wp_viewporter::WpViewporter,
    fractions: &fractional_manager::WpFractionalScaleManagerV1,
    base: &xdg_wm_base::XdgWmBase,
    parent: &xdg_surface::XdgSurface,
    q: &QueueHandle<Scaled>,
) -> (xdg_surface::XdgSurface, Canvas) {
    let surface = compositor.create_surface(q, ());
    fractions.get_fractional_scale(&surface, q, ());
    let viewport = viewporter.get_viewport(&surface, q, ());

    let positioner = base.create_positioner(q, ());
    positioner.set_size(20, 20);
    positioner.set_anchor_rect(10, 10, 1, 1);
    positioner.set_anchor(xdg_positioner::Anchor::TopLeft);
    positioner.set_gravity(xdg_positioner::Gravity::BottomRight);

    let xdg = base.get_xdg_surface(&surface, q, Role::Popup);
    xdg.get_popup(Some(parent), &positioner, q, ());
    surface.commit();

    let canvas = Canvas {
        surface,
        viewport: Some(viewport),
        _file: None,
    };

    (xdg, canvas)
}
