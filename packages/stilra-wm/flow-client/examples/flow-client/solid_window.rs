//! The default client: one solid-color window or layer surface, and what the second argument
//! asks it to do once it is on screen.
use super::*;
use wayland_client::{EventQueue, globals::GlobalList};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Toplevel = (
    xdg_wm_base::XdgWmBase,
    xdg_surface::XdgSurface,
    xdg_toplevel::XdgToplevel,
);

/// The arguments after the color.
struct Arguments {
    mode: String,
    detail: Option<String>,
}

impl Arguments {
    fn from_env() -> Self {
        let mut arguments = std::env::args().skip(2);

        Self {
            mode: arguments.next().unwrap_or_default(),
            detail: arguments.next(),
        }
    }

    fn is(&self, mode: &str) -> bool {
        self.mode == mode
    }

    /// Whether the window starts at 80 x 60 instead of 320 x 240.
    fn small(&self) -> bool {
        matches!(
            self.mode.as_str(),
            "float" | "fixed" | "title" | "dialog" | "fullscreen-float"
        )
    }

    /// Whether the window takes the size the compositor picks.
    fn follows_configure(&self) -> bool {
        matches!(self.mode.as_str(), "float" | "fullscreen-float" | "title")
    }

    fn starts_fullscreen(&self) -> bool {
        matches!(
            self.mode.as_str(),
            "fullscreen-initial"
                | "dma-fullscreen"
                | "dma-fullscreen-fence"
                | "dma-syncobj-fullscreen"
                | "dma-syncobj-fence"
        )
    }
}

/// The objects the exercises share.
struct Globals {
    list: GlobalList,
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    seat: wl_seat::WlSeat,
}

/// Pixels the window's buffers read.
struct Pixels {
    file: std::fs::File,
    pool: wl_shm_pool::WlShmPool,
    format: wl_shm::Format,
}

impl Pixels {
    fn new(color: u8, shm: &wl_shm::WlShm, handle: &QueueHandle<Client>) -> Result<Self> {
        let mut file = effect_client::pool_file()?;
        file.write_all(&vec![color; 320 * 240 * 4])?;
        let pool = shm.create_pool(file.as_fd(), 320 * 240 * 4, handle, ());
        let format = effect_client::buffer_format(&file)?;

        Ok(Self { file, pool, format })
    }

    fn buffer(&self, size: (i32, i32), handle: &QueueHandle<Client>) -> wl_buffer::WlBuffer {
        self.pool
            .create_buffer(0, size.0, size.1, 1280, self.format, handle, ())
    }
}

/// The mapped client and what its exercises need besides it.
struct Window {
    globals: Globals,
    pixels: Pixels,
    role: Option<Toplevel>,
    layer: Option<layer::ZwlrLayerSurfaceV1>,
    client: Client,
}

pub(super) fn run(color: u8) -> Result<()> {
    let arguments = Arguments::from_env();
    let (connection, globals, mut queue) = harness::connect::<Client>()?;
    let window = open(color, &arguments, globals, &queue.handle())?;
    exercise(window, &arguments, &mut queue, &connection)
}

/// Create the surface with its first buffer and role, and commit it.
fn open(
    color: u8,
    arguments: &Arguments,
    list: GlobalList,
    handle: &QueueHandle<Client>,
) -> Result<Window> {
    let globals = Globals {
        compositor: list.bind(handle, 1..=4, ())?,
        shm: list.bind(handle, 1..=1, ())?,
        seat: list.bind(handle, 1..=5, ())?,
        list,
    };
    globals.seat.get_keyboard(handle, ());
    globals.seat.get_pointer(handle, ());

    if arguments.is("touch-popup") {
        globals.seat.get_touch(handle, ());
    }

    let dm: wl_data_device_manager::WlDataDeviceManager = globals.list.bind(handle, 1..=3, ())?;
    let data_device = dm.get_data_device(&globals.seat, handle, ());
    let source = dm.create_data_source(handle, ());
    source.offer("text/plain".into());
    let uri_manager = client_clipboard::uri_manager(dm, &source);
    let pixels = Pixels::new(color, &globals.shm, handle)?;
    let size = if arguments.small() {
        (80, 60)
    } else {
        (320, 240)
    };
    let buffer = pixels.buffer(size, handle);
    let surface = globals.compositor.create_surface(handle, ());

    if let Some(detail) = &arguments.detail {
        if matches!(detail.as_str(), "async" | "vsync") {
            presentation_client::set_hint(&globals.list, &surface, handle, detail)?;
        }

        if content_type_client::is_kind(detail) {
            content_type_client::set_kind(&globals.list, &surface, handle, detail)?;
        }
    }

    effect_client::region(&globals.compositor, &surface, handle);

    let (role, layer) = if color == 255 || arguments.is("patch") {
        let layer = effect_client::setup_layer(&globals.list, &surface, handle)?;
        (None, Some(layer))
    } else {
        let role = toplevel(&globals.list, &surface, arguments, handle)?;
        (Some(role), None)
    };

    surface.frame(handle, ());

    if !arguments.is("pointer") {
        surface.commit();
    }

    let top = role.as_ref().map(|(_, _, top)| top);
    let client = Client {
        dialog: None,
        title: top
            .filter(|_| arguments.is("title"))
            .map(|top| (top.clone(), globals.seat.clone())),
        layer: None,
        fullscreen: top
            .filter(|_| arguments.mode.starts_with("fullscreen"))
            .cloned(),
        surface,
        buffer,
        data_device,
        source,
        offer: None,
        drag_offer: None,
        uri_manager,
        primary: primary_client::PrimarySide::bind(&globals.list, handle, &globals.seat)?,
        serial: 0,
        popup: None,
        busy: Vec::new(),
        done: false,
        presentation_tag: 0,
        layout_probe: client_events::LayoutProbe::bind(&globals.list, handle)?,
        follow: arguments
            .follows_configure()
            .then(|| resize_client::Follow {
                pool: pixels.pool.clone(),
                format: pixels.format,
                size: (80, 60),
                resized: false,
            }),
    };

    Ok(Window {
        globals,
        pixels,
        role,
        layer,
        client,
    })
}

/// Do what the mode asks, most of it once the window is on screen.
fn exercise(
    window: Window,
    arguments: &Arguments,
    queue: &mut EventQueue<Client>,
    connection: &Connection,
) -> Result<()> {
    let Window {
        globals,
        pixels,
        role,
        layer,
        mut client,
    } = window;
    let client = &mut client;
    let handle = &queue.handle();

    if arguments.is("pointer") {
        return client_events::point(&globals.list, handle, queue, client);
    }

    if arguments.is("presentation") {
        return presentation_client::run(&globals.list, queue, client, role.unwrap());
    }

    wait_until_shown(queue, client)?;

    if arguments.mode.starts_with("dma-") {
        let top = role.as_ref().map(|(_, _, top)| top);
        let mode = &arguments.mode;
        return dmabuf_client::exercise(mode, client, &globals.list, queue, connection, top);
    }

    if effect_client::patch_mode() {
        return effect_client::patches(client, queue, &pixels.file, &pixels.pool);
    }

    match arguments.mode.as_str() {
        "dialog" => {
            let (base, _, parent) = role.as_ref().unwrap();
            let buffer = || pixels.buffer((40, 30), handle);
            dialog_client::map_child(client, handle, &globals.compositor, base, parent, buffer);
            wait_until_shown(queue, client)
        }
        "paste" => client.paste(connection),
        "paste-primary" => client.paste_primary(connection),
        "popup" | "touch-popup" => {
            let parent = popup_client::Parent {
                globals: &globals.list,
                compositor: &globals.compositor,
                shm: &globals.shm,
                seat: &globals.seat,
                xdg: role.as_ref().map(|(_, xdg, _)| xdg),
                layer,
            };

            popup_client::exercise(parent, queue, client)
        }
        "sub" => {
            let Globals {
                list,
                compositor,
                shm,
                ..
            } = &globals;
            subsurface_client::exercise(list, queue, client, compositor, shm)
        }
        "reopen" => reopen(role.ok_or("expected toplevel")?, queue, client),
        _ => Ok(()),
    }
}

/// Give `surface` a toplevel with the state `arguments` ask for.
fn toplevel(
    globals: &GlobalList,
    surface: &wl_surface::WlSurface,
    arguments: &Arguments,
    handle: &QueueHandle<Client>,
) -> Result<Toplevel> {
    let base: xdg_wm_base::XdgWmBase = globals.bind(handle, 1..=1, ())?;
    let xdg = base.get_xdg_surface(surface, handle, ());
    let top = xdg.get_toplevel(handle, ());

    if let Some(app_id) = &arguments.detail {
        if arguments.is("--app-id") {
            eprintln!("app {} {app_id}", std::process::id());
        }

        top.set_app_id(app_id.clone());
    }

    if arguments.is("--tag") {
        let tag = arguments.detail.as_deref().unwrap_or_default();
        tag_client::set_tag(globals, &top, handle, tag)?;
    }

    if arguments.is("fixed") {
        top.set_min_size(80, 60);
        top.set_max_size(80, 60);
    } else if arguments.small() {
        top.set_min_size(40, 30);
        top.set_max_size(120, 90);
    }

    if arguments.starts_fullscreen() {
        let output: wl_output::WlOutput = globals.bind(handle, 1..=1, ())?;
        top.set_fullscreen(Some(&output));
    }

    Ok((base, xdg, top))
}

/// Dispatch until the compositor asks for the next frame.
fn wait_until_shown(queue: &mut EventQueue<Client>, client: &mut Client) -> Result<()> {
    client.done = false;

    while !client.done {
        queue.blocking_dispatch(client)?;
    }

    Ok(())
}

/// Close the window and map its surface again as a new one.
fn reopen(
    (base, xdg, top): Toplevel,
    queue: &mut EventQueue<Client>,
    client: &mut Client,
) -> Result<()> {
    let handle = &queue.handle();
    top.destroy();
    xdg.destroy();
    queue.roundtrip(client)?;
    base.get_xdg_surface(&client.surface, handle, ())
        .get_toplevel(handle, ());
    client.surface.commit();
    wait_until_shown(queue, client)
}
