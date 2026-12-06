//! X11 surface with receive-side timestamps on the private benchmark display.
use crate::content;
use std::io::Write;
use std::{env, fs, io, os::unix::net::UnixStream, path::Path};
use stilra_sys::time::monotonic_ns;
use stilra_x11::{Connection, Event, Packet};

const WINDOW_WIDTH: usize = 64;
const MAPPED_HEIGHT: usize = 48;
const CONTENT_HEIGHT: usize = 96;
const BYTES_PER_PIXEL: usize = 4;
const ROW_BYTES: usize = WINDOW_WIDTH * BYTES_PER_PIXEL;

/// Rows repainted on every key press, cycling through the content rows.
const KEY_PAINT_ROWS: usize = 16;
const KEY_PAINT_Y: u16 = 16;
const KEY_PAINT_CYCLE_ROWS: usize = 80;

const OPCODE_CREATE_GC: u8 = 55;
const OPCODE_PUT_IMAGE: u8 = 72;
const IMAGE_FORMAT_ZPIXMAP: u8 = 2;

/// Event mask bits: KeyPress, StructureNotify and FocusChange.
const EVENT_MASK_KEY_PRESS: u32 = 1;
const EVENT_MASK_STRUCTURE_NOTIFY: u32 = 1 << 17;
const EVENT_MASK_FOCUS_CHANGE: u32 = 1 << 21;

/// ConfigureWindow value-mask bits.
const CONFIGURE_WIDTH: u16 = 1 << 2;
const CONFIGURE_WIDTH_HEIGHT: u16 = (1 << 2) | (1 << 3);

/// Core atoms and property format used for the WM_CLASS workload.
const ATOM_WM_CLASS: u32 = 67;
const ATOM_STRING: u32 = 31;
const PROPERTY_FORMAT_BYTES: u8 = 8;
const WM_CLASS_VALUES: [&[u8]; 2] = [b"wm-bench\0BenchA\0", b"wm-bench\0BenchB\0"];
const ATOM_WM_HINTS: u32 = 35;
const URGENCY_HINT: u32 = 1 << 8;
const PROPERTY_FORMAT_WORDS: u8 = 32;

/// Length of the MIT-MAGIC-COOKIE-1 secret at the end of an authority file.
const COOKIE_LENGTH: usize = 16;

/// What the client does after it receives input focus.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Workload {
    /// Repaint a strip on every key press.
    Keys,
    /// After a `start` stdin line, update WM_CLASS and wait for the WM's response
    /// `count` times.
    Properties,
    /// Once the flow sends `start`, set the ICCCM urgency hint.
    Urgency,
}

impl Workload {
    fn parse(name: &str) -> Self {
        match name {
            "properties" => Self::Properties,
            "urgency" => Self::Urgency,
            _ => Self::Keys,
        }
    }
}

/// Block until the next event; any other packet kind is an error.
fn next_event(conn: &mut Connection) -> io::Result<Event> {
    conn.flush()?;

    loop {
        match conn.next_packet()? {
            Some(Packet::Event(event)) => return Ok(event),
            Some(other) => return Err(io::Error::other(format!("{other:?}"))),
            None => {
                conn.read()?;
            }
        }
    }
}

/// Raw second handle on the X socket, used for requests `Connection` has no helper for.
struct Canvas {
    stream: UnixStream,
    window: u32,
    gc: u32,
    depth: u8,
}

impl Canvas {
    /// Encode core PutImage with ZPixmap format for the private 64-pixel-wide window.
    fn paint(&mut self, y: u16, pixels: &[u8]) -> io::Result<()> {
        let rows = pixels.len() / ROW_BYTES;
        let length_words = (24 + pixels.len()) as u16 / 4;
        let mut request = vec![OPCODE_PUT_IMAGE, IMAGE_FORMAT_ZPIXMAP];
        request.extend(length_words.to_le_bytes());

        for id in [self.window, self.gc] {
            request.extend(id.to_le_bytes());
        }

        for coordinate in [WINDOW_WIDTH as u16, rows as u16, 0, y] {
            request.extend(coordinate.to_le_bytes());
        }

        // Left pad, depth and two padding bytes.
        request.extend([0, self.depth, 0, 0]);
        request.extend(pixels);

        self.stream.write_all(&request)
    }

    /// CreateGC with an empty value mask uses the server defaults.
    fn create_gc(&mut self) -> io::Result<()> {
        let mut request = vec![OPCODE_CREATE_GC, 0, 4, 0];

        for word in [self.gc, self.window, 0] {
            request.extend(word.to_le_bytes());
        }

        self.stream.write_all(&request)
    }
}

/// Find the display number of the private X server started by wm `pid`.
fn private_display(runtime: &str, pid: u32) -> super::Result<u16> {
    let suffix = format!("-{pid}.auth");
    let display = fs::read_dir(runtime)?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let name = entry.file_name();
            name.to_str()?
                .strip_prefix("wm-X")?
                .strip_suffix(&suffix)?
                .parse::<u16>()
                .ok()
        })
        .ok_or("no private X authority")?;

    let lock_owner = fs::read_to_string(format!("/tmp/.X{display}-lock"))?;

    if display == 0 || lock_owner.trim() != pid.to_string() {
        return Err("display does not belong to this wm".into());
    }

    Ok(display)
}

fn read_cookie(runtime: &str, display: u16, pid: u32) -> super::Result<Vec<u8>> {
    let authority = fs::read(Path::new(runtime).join(format!("wm-X{display}-{pid}.auth")))?;
    let cookie_start = authority
        .len()
        .checked_sub(COOKIE_LENGTH)
        .ok_or("invalid authority")?;
    let cookie = authority.get(cookie_start..).ok_or("invalid cookie")?;

    Ok(cookie.to_vec())
}

/// Connect and wait for the server setup to finish.
fn connect(display: u16, cookie: &[u8]) -> super::Result<(Connection, UnixStream)> {
    let socket = UnixStream::connect(format!("/tmp/.X11-unix/X{display}"))?;
    let raw_stream = socket.try_clone()?;
    let mut conn = Connection::new(socket, Some(cookie))?;
    raw_stream.set_nonblocking(false)?;
    conn.flush()?;

    loop {
        conn.read()?;

        if matches!(conn.next_packet()?, Some(Packet::Ready)) {
            return Ok((conn, raw_stream));
        }
    }
}

/// X11 client state while the event loop runs.
struct Client {
    conn: Connection,
    canvas: Canvas,
    pixels: Vec<u8>,
    workload: Workload,
    property_updates: usize,
    properties_measured: bool,
    /// First content row of the strip painted on the next key press.
    key_paint_row: usize,
}

impl Client {
    /// Create, size and map the window and its graphics context.
    fn open(
        mut conn: Connection,
        raw_stream: UnixStream,
        workload: Workload,
        property_updates: usize,
    ) -> super::Result<Self> {
        let screen = &conn.setup().unwrap().screens[0];
        let (root, depth) = (screen.root, screen.depth);
        let window = conn.allocate_id().ok_or("XID exhausted")?;
        conn.create_window(window, root)?;
        conn.select_input(
            window,
            EVENT_MASK_STRUCTURE_NOTIFY | EVENT_MASK_FOCUS_CHANGE | EVENT_MASK_KEY_PRESS,
        )?;
        conn.configure_window(
            window,
            CONFIGURE_WIDTH_HEIGHT,
            &[WINDOW_WIDTH as u32, MAPPED_HEIGHT as u32],
        )?;

        let gc = conn.allocate_id().ok_or("XID exhausted")?;
        let kind = env::var("WM_BENCH_CONTENT").unwrap_or_else(|_| "terminal".into());
        let mut pixels = Vec::new();
        content::draw(
            &mut pixels,
            &kind,
            WINDOW_WIDTH,
            CONTENT_HEIGHT,
            content::seed()?,
            "rgb",
        )?;

        conn.flush()?;
        let mut canvas = Canvas {
            stream: raw_stream,
            window,
            gc,
            depth,
        };

        canvas.create_gc()?;
        conn.map_window(window)?;

        Ok(Self {
            conn,
            canvas,
            pixels,
            workload,
            property_updates,
            properties_measured: false,
            key_paint_row: 0,
        })
    }

    fn handle(&mut self, event: Event) -> super::Result<()> {
        let window = self.canvas.window;

        match event {
            Event::Map { window: mapped, .. } if mapped == window => {
                let mapped_bytes = WINDOW_WIDTH * MAPPED_HEIGHT * BYTES_PER_PIXEL;
                self.canvas.paint(0, &self.pixels[..mapped_bytes])?;
            }
            Event::Focus {
                window: focused,
                entered: true,
            } if focused == window => self.handle_focus_in()?,
            Event::Key { pressed: true, .. } => {
                println!("key {}", monotonic_ns());
                self.paint_key_strip()?;
            }
            _ => {}
        }

        Ok(())
    }

    fn handle_focus_in(&mut self) -> super::Result<()> {
        println!("enter");

        if self.workload != Workload::Keys && !self.properties_measured {
            self.properties_measured = true;
            self.run_property_updates()?;
        }

        Ok(())
    }

    /// Scroll the strip by repainting the next slice of content rows.
    fn paint_key_strip(&mut self) -> super::Result<()> {
        self.key_paint_row = (self.key_paint_row + KEY_PAINT_ROWS) % KEY_PAINT_CYCLE_ROWS;
        let first_byte = self.key_paint_row * ROW_BYTES;
        let end_byte = (self.key_paint_row + KEY_PAINT_ROWS) * ROW_BYTES;
        self.canvas
            .paint(KEY_PAINT_Y, &self.pixels[first_byte..end_byte])?;

        Ok(())
    }

    /// Wait for a `start` line, then update WM_CLASS `property_updates` times.
    fn run_property_updates(&mut self) -> super::Result<()> {
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;

        if line.trim() != "start" {
            return Err("expected start".into());
        }

        let window = self.canvas.window;

        if self.workload == Workload::Urgency {
            let mut hints = [0; 36];
            hints[..4].copy_from_slice(&URGENCY_HINT.to_le_bytes());
            self.conn.change_property(
                window,
                ATOM_WM_HINTS,
                ATOM_WM_HINTS,
                PROPERTY_FORMAT_WORDS,
                &hints,
            )?;

            return Ok(());
        }

        let mut configure_times = Vec::with_capacity(self.property_updates);

        for update in 0..self.property_updates {
            let class = WM_CLASS_VALUES[update % WM_CLASS_VALUES.len()];

            // A refused tiled resize returns ConfigureNotify after the WM has
            // dispatched this update.
            self.conn.change_property(
                window,
                ATOM_WM_CLASS,
                ATOM_STRING,
                PROPERTY_FORMAT_BYTES,
                class,
            )?;
            self.conn.configure_window(window, CONFIGURE_WIDTH, &[17])?;
            let sent = monotonic_ns();
            self.wait_for_configure_response()?;
            configure_times.push(monotonic_ns() - sent);
        }

        println!("done {configure_times:?}");

        Ok(())
    }

    fn wait_for_configure_response(&mut self) -> super::Result<()> {
        let window = self.canvas.window;

        loop {
            let event = next_event(&mut self.conn)?;

            let Event::Configure {
                window: configured,
                synthetic: true,
                ..
            } = event
            else {
                continue;
            };

            if configured == window {
                return Ok(());
            }
        }
    }
}

/// Run the X11 client for wm `pid`. `args`: wm PID, workload, iteration count.
pub(super) fn run(args: &[String]) -> super::Result<()> {
    let [pid, workload, count] = args else {
        return Err("expected wm PID, workload and iteration count".into());
    };

    let pid = pid.parse::<u32>()?;
    let property_updates = count.parse::<usize>()?;
    let runtime = env::var("XDG_RUNTIME_DIR")?;
    let display = private_display(&runtime, pid)?;
    let cookie = read_cookie(&runtime, display, pid)?;

    let start = monotonic_ns();
    let (conn, raw_stream) = connect(display, &cookie)?;
    let mut client = Client::open(
        conn,
        raw_stream,
        Workload::parse(workload),
        property_updates,
    )?;
    println!("connect {start}");

    loop {
        let event = next_event(&mut client.conn)?;
        client.handle(event)?;
    }
}
