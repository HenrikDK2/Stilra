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
//! `scale-game`, `scale-game-legacy`: fullscreen toplevel in gray 95 at the
//! exact physical size or at the logical size; prints `game buffer <w>x<h>`.
//! `scale-gradient`: fullscreen toplevel at the exact physical size, 256 vertical gray bars
//! (bar i is gray i, from x = ceil(i W / 256)); prints `gradient buffer <w>x<h>`.
//! `scale-popup`: fractional toplevel (gray 95) with a 20x20 popup anchored at
//! 10,10 (gray 200); prints `popup configure <x> <y> <w> <h>` and `popup drawn`.
//! `scale-layer`: fractional top panel, 20 tall with exclusive zone 20 (gray
//! 255); prints `layer buffer <w>x<h>`.
use super::*;
use wayland_client::globals::GlobalList;
use wayland_protocols::wp::fractional_scale::v1::client as fractional;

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
    pub(super) output_mode: Option<(i32, i32)>,
    pub(super) output_geometry: bool,
    pub(super) output_name: String,
    pub(super) output_description: String,
    pub(super) xdg_name: String,
    pub(super) output_ready: bool,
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
        handle: &QueueHandle<Scaled>,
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
            harness::file_buffer(globals, handle, &file, width as u32, height as u32, format)?;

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
    let handle = &queue.handle();
    let mut state = Scaled {
        preferred: 120,
        ..Scaled::default()
    };

    print_output(&globals, &mut queue, &mut state)?;

    let compositor: wl_compositor::WlCompositor = globals.bind(handle, 4..=4, ())?;
    let viewporter: wp_viewporter::WpViewporter = globals.bind(handle, 1..=1, ())?;
    let fractions: fractional::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1 =
        globals.bind(handle, 1..=1, ())?;
    let legacy = mode.ends_with("legacy");

    if legacy {
        let seat: wl_seat::WlSeat = globals.bind(handle, 1..=5, ())?;
        seat.get_pointer(handle, ());
    }

    let surface = compositor.create_surface(handle, ());
    let mut canvas = Canvas {
        viewport: (!legacy).then(|| viewporter.get_viewport(&surface, handle, ())),
        surface,
        _file: None,
    };

    if !legacy {
        fractions.get_fractional_scale(&canvas.surface, handle, ());
    }

    let base: xdg_wm_base::XdgWmBase = globals.bind(handle, 1..=3, ())?;
    let (window, panel) = assign_role(mode, &globals, handle, &base, &canvas.surface)?;
    canvas.surface.commit();
    let mut popup = None;

    loop {
        // A roundtrip below may already have delivered the next configure.
        if state.configure.is_none() {
            queue.blocking_dispatch(&mut state)?;
        }

        let Some((role, serial, width, height)) = state.configure.take() else {
            continue;
        };

        let logical = (width.max(1), height.max(1));
        let exact = physical(logical, state.preferred);

        // Printed after a roundtrip: the compositor has handled the commit
        // before a flow reads the line.
        let announce: String;

        match role {
            Role::Layer => {
                panel.as_ref().ok_or("no layer")?.ack_configure(serial);
                canvas.draw(&globals, handle, exact, logical, |_, _| 255)?;
                announce = format!("layer buffer {}x{}", exact.0, exact.1);
            }
            Role::Window => {
                window.as_ref().ok_or("no window")?.ack_configure(serial);
                announce = draw_window(
                    mode,
                    &mut canvas,
                    &globals,
                    handle,
                    logical,
                    state.preferred,
                )?;

                if mode == "scale-popup" && popup.is_none() {
                    let xdg = window.as_ref().ok_or("no window")?;
                    popup = Some(open_popup(
                        &compositor,
                        &viewporter,
                        &fractions,
                        &base,
                        xdg,
                        handle,
                    ));
                }
            }
            Role::Popup => {
                let (xdg, canvas) = popup.as_mut().ok_or("no popup")?;
                xdg.ack_configure(serial);
                let (x, y, w, h) = state.popup.ok_or("no popup configure")?;
                eprintln!("popup configure {x} {y} {w} {h}");
                canvas.draw(
                    &globals,
                    handle,
                    physical((w, h), state.preferred),
                    (w, h),
                    |_, _| 200,
                )?;
                announce = "popup drawn".into();
            }
        }

        queue.roundtrip(&mut state)?;

        if !announce.is_empty() {
            eprintln!("{announce}");
        }
    }
}

fn draw_window(
    mode: &str,
    canvas: &mut Canvas,
    globals: &GlobalList,
    handle: &QueueHandle<Scaled>,
    logical: (i32, i32),
    preferred: u32,
) -> Result<String, Error> {
    let exact = physical(logical, preferred);

    // The caller prints this after a roundtrip, so the compositor has
    // handled the commit before a flow reads the line.
    let announce = match mode {
        "scale-legacy" => {
            let half = logical.0 / 2;
            canvas.draw(globals, handle, logical, logical, |x, _| {
                if x < half { 50 } else { 200 }
            })?;
            format!("legacy buffer {}x{}", logical.0, logical.1)
        }
        "scale-popup" => {
            canvas.draw(globals, handle, exact, logical, |_, _| 95)?;
            String::new()
        }
        "scale-game" => {
            canvas.draw(globals, handle, exact, logical, |_, _| 95)?;
            format!("game buffer {}x{}", exact.0, exact.1)
        }
        "scale-gradient" => {
            let width = exact.0;
            canvas.draw(globals, handle, exact, logical, move |x, _| {
                (i64::from(x) * 256 / i64::from(width)) as u8
            })?;
            format!("gradient buffer {}x{}", exact.0, exact.1)
        }
        "scale-game-legacy" => {
            canvas.draw(globals, handle, logical, logical, |_, _| 95)?;
            format!("game buffer {}x{}", logical.0, logical.1)
        }
        _ => {
            canvas.draw(globals, handle, exact, logical, |x, _| {
                if x % 2 == 0 { 40 } else { 200 }
            })?;
            format!(
                "fractional buffer {}x{} logical {}x{} scale {preferred}",
                exact.0, exact.1, logical.0, logical.1
            )
        }
    };

    Ok(announce)
}

/// Prints `output scale <n> logical <w>x<h>` from wl_output and xdg-output.
fn print_output(
    globals: &GlobalList,
    queue: &mut wayland_client::EventQueue<Scaled>,
    state: &mut Scaled,
) -> Result<(), Error> {
    let handle = &queue.handle();
    let output: wl_output::WlOutput = globals.bind(handle, 4..=4, ())?;
    let outputs: xdg_output_manager::ZxdgOutputManagerV1 = globals.bind(handle, 3..=3, ())?;
    outputs.get_xdg_output(&output, handle, ());
    queue.roundtrip(state)?;

    if !state.output_ready {
        return Err("incomplete output metadata at wl_output.done".into());
    }

    let (width, height) = state.logical_output.ok_or("no xdg-output size")?;
    eprintln!(
        "output scale {} logical {width}x{height}",
        state.output_scale
    );

    Ok(())
}

/// Makes `surface` a top layer panel (`scale-layer`) or a toplevel.
fn assign_role(
    mode: &str,
    globals: &GlobalList,
    handle: &QueueHandle<Scaled>,
    base: &xdg_wm_base::XdgWmBase,
    surface: &wl_surface::WlSurface,
) -> Result<
    (
        Option<xdg_surface::XdgSurface>,
        Option<layer::ZwlrLayerSurfaceV1>,
    ),
    Error,
> {
    if mode != "scale-layer" {
        let xdg = base.get_xdg_surface(surface, handle, Role::Window);
        let toplevel = xdg.get_toplevel(handle, ());

        if mode.starts_with("scale-game") || mode == "scale-gradient" {
            toplevel.set_fullscreen(None);
        }

        return Ok((Some(xdg), None));
    }

    let shell: shell::ZwlrLayerShellV1 = globals.bind(handle, 1..=4, ())?;
    let panel = shell.get_layer_surface(
        surface,
        None,
        shell::Layer::Top,
        "panel".into(),
        handle,
        Role::Layer,
    );
    panel.set_anchor(layer::Anchor::Top | layer::Anchor::Left | layer::Anchor::Right);
    panel.set_size(0, 20);
    panel.set_exclusive_zone(20);

    Ok((None, Some(panel)))
}

/// A 20x20 popup anchored at 10,10 of the window, drawn on configure.
fn open_popup(
    compositor: &wl_compositor::WlCompositor,
    viewporter: &wp_viewporter::WpViewporter,
    fractions: &fractional::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    base: &xdg_wm_base::XdgWmBase,
    parent: &xdg_surface::XdgSurface,
    handle: &QueueHandle<Scaled>,
) -> (xdg_surface::XdgSurface, Canvas) {
    let surface = compositor.create_surface(handle, ());
    fractions.get_fractional_scale(&surface, handle, ());
    let viewport = viewporter.get_viewport(&surface, handle, ());

    let positioner = base.create_positioner(handle, ());
    positioner.set_size(20, 20);
    positioner.set_anchor_rect(10, 10, 1, 1);
    positioner.set_anchor(xdg_positioner::Anchor::TopLeft);
    positioner.set_gravity(xdg_positioner::Gravity::BottomRight);

    let xdg = base.get_xdg_surface(&surface, handle, Role::Popup);
    xdg.get_popup(Some(parent), &positioner, handle, ());
    surface.commit();

    let canvas = Canvas {
        surface,
        viewport: Some(viewport),
        _file: None,
    };

    (xdg, canvas)
}
