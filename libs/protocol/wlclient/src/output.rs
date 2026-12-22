//! Output tracking: name and scale of every `wl_output`.

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    globals::GlobalListContents,
    protocol::{wl_output, wl_registry},
};

use crate::Globals;

/// Highest `wl_output` version bound: adds `name` and `release`.
const MAX_OUTPUT_VERSION: u32 = 4;

/// Output version with the `done` event; earlier outputs apply each event alone.
const OUTPUT_VERSION_DONE: u32 = 2;

/// Output version with the `release` request.
const OUTPUT_VERSION_RELEASE: u32 = 3;

/// Interface name the registry advertises outputs under.
const OUTPUT_INTERFACE: &str = "wl_output";

/// Stable identifier of an output: its registry global name.
pub type OutputId = u32;

/// One bound output and the properties the compositor reported.
///
/// ```no_run
/// # use stilra_wlclient::Outputs;
/// # fn list(outputs: &Outputs) {
/// for output in outputs.iter() {
///     println!("{} {} scale {}", output.id(), output.name(), output.scale());
/// }
/// # }
/// ```
pub struct Output {
    id: OutputId,
    proxy: wl_output::WlOutput,
    name: String,
    description: String,
    scale: i32,
    rotated: bool,
    mode: Option<(i32, i32, i32)>,
    /// Name or scale changed since the last notification, or never notified.
    changed: bool,
    /// The compositor sent the first complete description.
    announced: bool,
}

impl Output {
    pub fn id(&self) -> OutputId {
        self.id
    }

    pub fn wl_output(&self) -> &wl_output::WlOutput {
        &self.proxy
    }

    /// Connector name such as `DP-1`; empty before `wl_output` version 4.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Make, model and serial as the config names the monitor; empty before version 4.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Whether the properties are known; false only right after the output appeared.
    pub fn announced(&self) -> bool {
        self.announced
    }

    /// Integer buffer scale, at least 1.
    pub fn scale(&self) -> i32 {
        self.scale
    }

    /// Current mode dimensions in physical pixels, if the output has a mode.
    pub fn mode_size(&self) -> Option<(i32, i32)> {
        self.mode.map(|(width, height, _)| (width, height))
    }

    /// Current mode dimensions in physical pixels, swapped for 90°/270° transforms.
    pub fn oriented_mode_size(&self) -> Option<(i32, i32)> {
        self.mode.map(|(width, height, _)| {
            if self.rotated {
                (height, width)
            } else {
                (width, height)
            }
        })
    }
}

/// Every output the compositor advertises, including hotplugged ones.
///
/// The app owns an `Outputs`, exposes it through [`OutputHandler`], and
/// routes the registry to it with `delegate_outputs!`. Handlers run once an
/// output's properties are complete (on `done`) and only when its name or
/// scale changed.
///
/// ```no_run
/// use stilra_wlclient::{OutputHandler, OutputId, Outputs, Source};
///
/// struct App {
///     outputs: Outputs,
/// }
///
/// impl OutputHandler for App {
///     fn outputs(&mut self) -> &mut Outputs {
///         &mut self.outputs
///     }
///
///     fn output_changed(&mut self, id: OutputId) {
///         let output = self.outputs.get(id).unwrap();
///         println!("{} at scale {}", output.name(), output.scale());
///     }
///
///     fn output_removed(&mut self, id: OutputId) {
///         println!("output {id} gone");
///     }
/// }
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_outputs!(App);
///
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// let (mut source, globals) = Source::<App>::connect()?;
/// let outputs = Outputs::new(&globals, &source.handle());
/// let mut app = App { outputs };
/// source.roundtrip(&mut app)?;
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct Outputs {
    list: Vec<Output>,
}

/// App side of output tracking.
pub trait OutputHandler: Sized + 'static {
    fn outputs(&mut self) -> &mut Outputs;

    /// Output `id` appeared or its name or scale changed.
    fn output_changed(&mut self, id: OutputId);

    /// Output `id` was unplugged; it is no longer in [`Outputs`].
    fn output_removed(&mut self, id: OutputId);
}

impl Outputs {
    /// Bind the outputs advertised at connect time.
    pub fn new<D>(globals: &Globals, queue: &QueueHandle<D>) -> Self
    where
        D: Dispatch<wl_output::WlOutput, OutputId> + 'static,
    {
        let mut outputs = Self::default();
        let registry = globals.list().registry();

        globals.list().contents().with_list(|list| {
            for global in list
                .iter()
                .filter(|global| global.interface == OUTPUT_INTERFACE)
            {
                outputs.bind(registry, global.name, global.version, queue);
            }
        });

        outputs
    }

    pub fn get(&self, id: OutputId) -> Option<&Output> {
        self.list.iter().find(|output| output.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Output> {
        self.list.iter()
    }

    fn get_mut(&mut self, id: OutputId) -> Option<&mut Output> {
        self.list.iter_mut().find(|output| output.id == id)
    }

    fn bind<D>(
        &mut self,
        registry: &wl_registry::WlRegistry,
        id: OutputId,
        version: u32,
        queue: &QueueHandle<D>,
    ) where
        D: Dispatch<wl_output::WlOutput, OutputId> + 'static,
    {
        let proxy = registry.bind(id, version.min(MAX_OUTPUT_VERSION), queue, id);

        self.list.push(Output {
            id,
            proxy,
            name: String::new(),
            description: String::new(),
            scale: 1,
            rotated: false,
            mode: None,
            changed: true,
            announced: false,
        });
    }

    /// Forget output `id`; returns whether it was tracked.
    fn remove(&mut self, id: OutputId) -> bool {
        let Some(index) = self.list.iter().position(|output| output.id == id) else {
            return false;
        };

        let output = self.list.swap_remove(index);

        if output.proxy.version() >= OUTPUT_VERSION_RELEASE {
            output.proxy.release();
        }

        true
    }
}

/// Drop output `id` if tracked and tell the app.
fn remove_output<D: OutputHandler>(state: &mut D, id: OutputId) {
    if state.outputs().remove(id) {
        state.output_removed(id);
    }
}

/// Hotplug: bind new outputs, drop removed ones.
impl<D> Dispatch<wl_registry::WlRegistry, GlobalListContents, D> for Outputs
where
    D: Dispatch<wl_registry::WlRegistry, GlobalListContents>
        + Dispatch<wl_output::WlOutput, OutputId>
        + OutputHandler,
{
    fn event(
        state: &mut D,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        queue: &QueueHandle<D>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == OUTPUT_INTERFACE => {
                state.outputs().bind(registry, name, version, queue);
            }
            wl_registry::Event::GlobalRemove { name } => remove_output(state, name),
            _ => (),
        }
    }
}

/// Output properties; handlers run when a complete update changed name or scale.
impl<D> Dispatch<wl_output::WlOutput, OutputId, D> for Outputs
where
    D: Dispatch<wl_output::WlOutput, OutputId> + OutputHandler,
{
    fn event(
        state: &mut D,
        proxy: &wl_output::WlOutput,
        event: wl_output::Event,
        id: &OutputId,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let Some(output) = state.outputs().get_mut(*id) else {
            return;
        };

        let done = matches!(event, wl_output::Event::Done);

        match event {
            wl_output::Event::Name { name } if output.name != name => {
                output.name = name;
                output.changed = true;
            }
            wl_output::Event::Description { description } if output.description != description => {
                output.description = description;
                output.changed = true;
            }
            wl_output::Event::Scale { factor } if factor > 0 && output.scale != factor => {
                output.scale = factor;
                output.changed = true;
            }
            wl_output::Event::Geometry {
                transform: WEnum::Value(transform),
                ..
            } => {
                let rotated = matches!(
                    transform,
                    wl_output::Transform::_90
                        | wl_output::Transform::_270
                        | wl_output::Transform::Flipped90
                        | wl_output::Transform::Flipped270
                );
                if output.rotated != rotated {
                    output.rotated = rotated;
                    output.changed = true;
                }
            }
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                refresh,
            } if flags.contains(wl_output::Mode::Current)
                && output.mode != Some((width, height, refresh)) =>
            {
                output.mode = Some((width, height, refresh));
                output.changed = true;
                stilra_log::info!(
                    "output",
                    registry_id = id,
                    width = width,
                    height = height,
                    refresh_mhz = refresh,
                    "Wayland output mode"
                );
            }

            _ => (),
        }

        // Outputs without `done` apply every property event on its own.
        let complete = done || proxy.version() < OUTPUT_VERSION_DONE;

        if !complete || !output.changed {
            return;
        }

        output.changed = false;
        output.announced = true;
        state.output_changed(*id);
    }
}
