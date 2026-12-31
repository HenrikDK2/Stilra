//! Wayland state of the picker: globals, input devices and the event list
//! `Host` turns into model changes. Protocol glue only.
use super::{
    feed::Feed,
    surface::Kind,
    thumbs::Thumbs,
    ui::input::{Key, Pointer},
};

use std::sync::{Arc, atomic::AtomicBool};
use stilra_wlclient::{
    Scale, ScaleHandler, Scaling, Seat, Size,
    layer::{LayerHandler, ZwlrLayerShellV1},
    wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter,
};

use stilra_wlclient::wayland_protocols::ext::background_effect::v1::client as background_effect;

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_compositor::WlCompositor,
        wl_data_device_manager::WlDataDeviceManager,
        wl_output::{self, WlOutput},
        wl_registry::{self, WlRegistry},
        wl_shm::WlShm,
        wl_surface::{self, WlSurface},
    },
};

/// What happened since the last `Host` step.
#[derive(Debug)]
pub enum Event {
    Configure(Kind, Size),
    Closed(Kind),
    /// The surface entered an output (`State::output_of` knows it).
    Entered(Kind),
    /// The compositor prefers a new scale for the surface: repaint at its size.
    Scale,
    BufferScale(Kind, WlSurface, i32),
    Key(Kind, Key),
    BindModifiers(stilra_wlclient::KeyMods),
    Pointer(Kind, Pointer),
    ColorPosition(f64, f64, bool),
    /// A button other than the left one went down (evdev code).
    Button(Kind, u32),
}

pub struct OutputName {
    pub global_name: u32,
    pub proxy: WlOutput,
    pub name: String,
}

type EffectManager =
    background_effect::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1;

#[derive(Default)]
pub struct Globals {
    pub cursor_shapes:
        Option<stilra_wlclient::cursor_shapes::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
    pub compositor: Option<WlCompositor>,
    pub shm: Option<WlShm>,
    pub shell: Option<ZwlrLayerShellV1>,
    pub outputs: Vec<OutputName>,
    pub scaling: Scaling,
    pub solid: stilra_app::SolidProtocols,
    /// Background blur for the frosted dialog cards.
    pub frost: Option<(EffectManager, Arc<AtomicBool>)>,
    data_manager: Option<WlDataDeviceManager>,
}

#[derive(Default)]
pub struct State {
    pub globals: Globals,
    pub events: Vec<Event>,
    pub feed: Feed,
    pub thumbs: Thumbs,
    /// Output each overlay surface last entered.
    pub entered: Vec<(Kind, String)>,
    pub seat: Seat<Kind>,
    pub clipboard: Option<stilra_app::text_field::Clipboard>,
}

impl State {
    pub fn output_of(&self, kind: Kind) -> Option<&str> {
        self.entered
            .iter()
            .rev()
            .find(|(entered, _)| *entered == kind)
            .map(|(_, name)| name.as_str())
    }

    pub(crate) fn record_enter(&mut self, kind: Kind, name: String) {
        self.entered
            .retain(|(entered, existing)| !(*entered == kind && existing == &name));
        self.entered.push((kind, name));
        self.events.push(Event::Entered(kind));
    }

    pub(crate) fn record_leave(&mut self, kind: Kind, name: &str) {
        self.entered
            .retain(|(entered, existing)| !(*entered == kind && existing == name));
    }

    pub(crate) fn remove_output_by_name(&mut self, name: &str) {
        if !name.is_empty() {
            self.entered.retain(|(_, existing)| existing != name);
        }
    }

    /// Frost staging for dialog cards; the cards stay opaque without it.
    pub fn frost(&self) -> Option<stilra_app::Frost> {
        let compositor = self.globals.compositor.as_ref()?;
        let (manager, supported) = self.globals.frost.clone()?;

        Some(stilra_app::Frost::from_manager(
            Some(manager),
            supported,
            compositor,
        ))
    }

    pub fn ready(&self) -> bool {
        let globals = &self.globals;

        globals.compositor.is_some() && globals.shm.is_some() && globals.shell.is_some()
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(pos) = state
                    .globals
                    .outputs
                    .iter()
                    .position(|output| output.global_name == name)
                {
                    let removed = state.globals.outputs.swap_remove(pos);
                    removed.proxy.release();
                    state.remove_output_by_name(&removed.name);
                }
            }
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                let globals = &mut state.globals;

                match interface.as_str() {
                    "wp_cursor_shape_manager_v1" => {
                        globals.cursor_shapes = Some(registry.bind(name, 1, queue, ()))
                    }
                    "wl_compositor" => {
                        globals.compositor = Some(registry.bind(name, version.min(6), queue, ()))
                    }
                    "ext_background_effect_manager_v1" => {
                        let supported = Arc::new(AtomicBool::new(false));
                        let manager = registry.bind(name, 1, queue, supported.clone());
                        globals.frost = Some((manager, supported));
                    }
                    "wl_shm" => globals.shm = Some(registry.bind(name, 1, queue, ())),
                    "wp_fractional_scale_manager_v1" => globals
                        .scaling
                        .set_fractional_manager(registry.bind(name, 1, queue, ())),
                    "wp_viewporter" => {
                        let viewport: WpViewporter = registry.bind(name, 1, queue, ());
                        globals.scaling.set_viewporter(viewport.clone());
                        globals.solid.set_viewporter(viewport);
                    }
                    "zwlr_layer_shell_v1" => {
                        globals.shell = Some(registry.bind(name, version.min(4), queue, ()))
                    }
                    "wl_seat" => state
                        .seat
                        .attach(registry.bind(name, version.min(5), queue, ())),
                    "wl_data_device_manager" => {
                        globals.data_manager = Some(registry.bind(name, version.min(3), queue, ()));
                    }
                    "wl_output" if version >= 4 => {
                        let proxy = registry.bind(name, 4, queue, ());

                        globals.outputs.push(OutputName {
                            global_name: name,
                            proxy,
                            name: String::new(),
                        });
                    }
                    _ => globals.solid.announced(registry, name, &interface, queue),
                }

                if state.clipboard.is_none()
                    && let Some(manager) = &globals.data_manager
                    && let Some(seat) = state.seat.wl_seat()
                {
                    state.clipboard = stilra_app::text_field::Clipboard::from_manager(
                        manager.clone(),
                        seat,
                        queue,
                    )
                    .inspect_err(|error| {
                        stilra_log::warn!("portal-picker", error = error, "no text clipboard");
                    })
                    .ok();
                }
            }
            _ => {}
        }
    }
}

stilra_app::delegate_text_clipboard!(State);

impl stilra_app::text_field::ClipboardClient for State {
    fn text_clipboard(&mut self) -> Option<&mut stilra_app::text_field::Clipboard> {
        self.clipboard.as_mut()
    }

    fn text_paste(&mut self, _: stilra_app::text_field::Paste) {}
}

stilra_wlclient::delegate_scaling!(State);
stilra_app::delegate_solid_overlay!(State);
stilra_app::delegate_frost!(State);

impl ScaleHandler for State {
    type Key = Kind;

    fn scale_changed(&mut self, _: Kind, _: Scale) {
        self.events.push(Event::Scale);
    }
}

stilra_wlclient::delegate_core!(State);
stilra_wlclient::delegate_layer!(State);

impl Dispatch<WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event
            && let Some(known) = state
                .globals
                .outputs
                .iter_mut()
                .find(|known| &known.proxy == output)
        {
            known.name = name;
        }
    }
}

impl Dispatch<WlSurface, Kind> for State {
    fn event(
        state: &mut Self,
        surface: &WlSurface,
        event: wl_surface::Event,
        kind: &Kind,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_surface::Event::PreferredBufferScale { factor } => {
                state
                    .events
                    .push(Event::BufferScale(*kind, surface.clone(), factor));
            }
            wl_surface::Event::Enter { output } => {
                if let Some(name) = state
                    .globals
                    .outputs
                    .iter()
                    .find(|known| known.proxy == output)
                    .map(|known| known.name.clone())
                {
                    state.record_enter(*kind, name);
                }
            }
            wl_surface::Event::Leave { output } => {
                if let Some(name) = state
                    .globals
                    .outputs
                    .iter()
                    .find(|known| known.proxy == output)
                    .map(|known| known.name.clone())
                {
                    state.record_leave(*kind, &name);
                }
            }
            _ => {}
        }
    }
}

impl LayerHandler for State {
    type Key = Kind;

    fn layer_configure(&mut self, kind: Kind, size: Size) {
        self.events.push(Event::Configure(kind, size));
    }

    fn layer_closed(&mut self, kind: Kind) {
        self.events.push(Event::Closed(kind));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leave_and_output_removal_clear_entered_outputs() {
        let mut state = State::default();
        state.record_enter(Kind::Picker, "DP-1".into());
        state.record_enter(Kind::Picker, "DP-2".into());
        assert_eq!(state.output_of(Kind::Picker), Some("DP-2"));

        state.record_leave(Kind::Picker, "DP-2");
        assert_eq!(state.output_of(Kind::Picker), Some("DP-1"));

        state.remove_output_by_name("DP-1");
        assert_eq!(state.output_of(Kind::Picker), None);
    }
}
