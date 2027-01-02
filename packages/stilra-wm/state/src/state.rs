//! Everything the compositor knows. Behaviour extends [`State`] through traits in the crates above.

use crate::Surface;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_core_api::layout::Rect;
use wm_core_api::{damage::Damage, pixels::PixelStorage};
use wm_desktop_model::focus::Desktop;
use wm_output::outputs::Output;
use wm_settings::config::HdrMode;
use wm_trace_model::Trace;

/// Everything the compositor knows, grouped by the part that owns it.
///
/// Fields drop in this order: captures and client buffers go before the renderer they used,
/// the windows after it.
pub struct State {
    pub diagnostics: wm_diagnostics_model::Diagnostics,

    // Clients and the session.
    pub capture: wm_capture_model::Capture,
    pub consent: wm_capture_model::consent::Consent,
    /// When client buffers may be read and when they are released.
    pub sync: wm_commit_model::sync::BufferSync,
    pub shell: wm_shell_model::shell::ShellState,
    pub panel: wm_shell_model::panel::Panel,
    pub x: wm_xwayland::XState,
    pub selection: wm_shell_model::selection::Selection,
    pub session: wm_seat_model::session_state::SessionState,

    // Input.
    pub pointer: wm_seat_model::pointer::PointerState,
    pub ime: wm_shell_model::input_method::InputMethod,
    pub seat: wm_seat_model::handlers::Seat,
    pub serial: u32,

    // Drawing.
    /// Renderer state: Vulkan device, colour pipeline, animations, effects.
    pub render: crate::Renderer,
    pub direct: wm_scanout_model::direct::DirectScanout,
    /// The monitors while several are drawn; one of them has its parts in this struct.
    pub views: wm_scanout_model::views::Views,
    pub clock: wm_view_model::frame_clock::FrameClock,
    pub frame: PixelStorage,
    pub shm: wm_commit_model::shm_state::ShmState,
    pub dirty: Damage,
    pub callbacks: wm_surface_model::frame_callbacks::FrameCallbacks,
    pub overlays: wm_view_model::overlays::Overlays,

    // Windows and their arrangement.
    pub arranger: crate::ArrangeHooks,
    pub scratch: crate::Scratch,
    pub surfaces: Vec<Surface>,
    pub model: Desktop,
    pub trace: Trace,
    pub drag: Option<wm_seat_model::drag::Drag>,
    pub next_id: u32,
    pub focused: Option<WlSurface>,
    pub demand_focus: Option<u32>,
    pub cleanup: wm_seat_model::quiet::Cleanup,
    pub style: wm_view_model::style::Style,

    // Outputs. `w` and `h` span all of them, in physical pixels.
    pub w: i32,
    pub h: i32,
    /// Output scale; layout and clients use `w`, `h` divided by it.
    pub scale: wm_output::scale::Scale,
    /// Never empty; index 0 is the primary output.
    pub outputs: Vec<Output>,
    pub displays: wm_view_model::displays::Displays,
    pub hdr: wm_view_model::hdr_policy::HdrPolicy,
}

impl State {
    #[inline]
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }

    #[inline]
    pub fn surface_mut(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.surfaces.iter_mut().find(|s| s.obj == *obj)
    }

    /// X root units use one scale across the packed canvas.
    #[inline]
    pub fn xscale(&self) -> wm_output::scale::Scale {
        self.displays.scaling.xscale(self.scale)
    }

    /// HDR and SDR outputs are drawn together.
    #[inline]
    pub fn mixed_hdr(&self) -> bool {
        self.hdr.per_output.is_some()
            && self.render.output_color.is_some()
            && self.outputs.iter().any(|output| !output.hdr)
    }

    /// The `hdr` mode of output `name`: runtime choice, config, `output { hdr }`.
    pub fn hdr_mode(&self, name: &str) -> Option<HdrMode> {
        let description = self
            .outputs
            .iter()
            .chain(&self.displays.unplugged)
            .find(|output| output.name == name)
            .map_or("", |output| output.description.as_str());

        Self::listed_hdr(&self.hdr.overrides, name, "")
            .or_else(|| Self::listed_hdr(&self.hdr.named, name, description))
            .or(self.hdr.global)
    }

    /// The entry of `list` for an output, its description winning over its connector.
    pub fn listed_hdr(
        list: &[(String, HdrMode)],
        connector: &str,
        description: &str,
    ) -> Option<HdrMode> {
        let lookup = |name| {
            list.iter()
                .find(|(held, _)| held == name)
                .map(|(_, mode)| *mode)
        };

        (!description.is_empty())
            .then(|| lookup(description))
            .flatten()
            .or_else(|| lookup(connector))
    }

    /// The canvas gets another size: captured frames of the old one are void.
    pub fn capture_canvas_changed(&mut self) {
        self.capture.invalidate_frame();

        for stream in &mut self.capture.streams {
            if let Some(copy) = &mut stream.copying {
                copy.masked = true;
            }

            stream.damage_all();
        }
    }

    /// Hands the programs started next a token that lets their window take focus.
    pub fn pass_activation_token(&mut self) {
        let token = self.shell.activation.issue(true);
        self.session.programs.set_activation_token(token);
    }

    /// A resource died: the next cleanup pass must scan for it.
    #[inline]
    pub fn note_resource_loss(&mut self) {
        self.cleanup.destroyed = true;
    }

    /// Counted so a dispatch of nothing but frame callbacks skips the scans.
    #[inline]
    pub fn note_callback_request(&mut self) {
        self.cleanup.callback_requests += 1;
    }
}
