//! X11 surface with receive-side timestamps on the private benchmark display.
use std::io::Write;
use std::{env, fs, io, os::unix::net::UnixStream, path::Path};
use wm_sys::time::monotonic_ns;
use wm_x11::{Connection, Event, Packet};

fn event(c: &mut Connection) -> io::Result<Event> {
    c.flush()?;
    loop {
        match c.next_packet()? {
            Some(Packet::Event(e)) => return Ok(e),
            Some(other) => return Err(io::Error::other(format!("{other:?}"))),
            None => {
                c.read()?;
            }
        }
    }
}

// Encode core PutImage with ZPixmap format for the private 64-pixel-wide window.
fn paint(
    stream: &mut UnixStream,
    window: u32,
    gc: u32,
    depth: u8,
    y: u16,
    pixels: &[u8],
) -> io::Result<()> {
    let rows = pixels.len() / (64 * 4);
    let mut request = vec![72, 2];
    request.extend(((24 + pixels.len()) as u16 / 4).to_le_bytes());
    for id in [window, gc] {
        request.extend(id.to_le_bytes());
    }
    for coordinate in [64, rows as u16, 0, y] {
        request.extend(coordinate.to_le_bytes());
    }
    request.extend([0, depth, 0, 0]);
    request.extend(pixels);
    stream.write_all(&request)
}

#[expect(
    clippy::excessive_nesting,
    reason = "quality backlog: flatten nested branches"
)]
#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: split X11 workload setup from the event loop"
)]
pub(super) fn run(args: &[String]) -> super::Result<()> {
    let [pid, workload, count] = args else {
        return Err("expected wm PID, workload and iteration count".into());
    };
    let pid = pid.parse::<u32>()?;
    let n = count.parse::<usize>()?;
    let runtime = env::var("XDG_RUNTIME_DIR")?;
    let paths = fs::read_dir(&runtime)?;
    let display = paths
        .filter_map(Result::ok)
        .find_map(|e| {
            let name = e.file_name();
            name.to_str()?
                .strip_prefix("wm-X")?
                .strip_suffix(&format!("-{pid}.auth"))?
                .parse::<u16>()
                .ok()
        })
        .ok_or("no private X authority")?;
    if display == 0
        || fs::read_to_string(format!("/tmp/.X{display}-lock"))?.trim() != pid.to_string()
    {
        return Err("display does not belong to this wm".into());
    }
    let authority = fs::read(Path::new(&runtime).join(format!("wm-X{display}-{pid}.auth")))?;
    let cookie = authority
        .get(authority.len().checked_sub(16).ok_or("invalid authority")?..)
        .ok_or("invalid cookie")?;
    let start = monotonic_ns();
    let socket = UnixStream::connect(format!("/tmp/.X11-unix/X{display}"))?;
    let mut mode = socket.try_clone()?;
    let mut c = Connection::new(socket, Some(cookie))?;
    mode.set_nonblocking(false)?;
    c.flush()?;
    loop {
        c.read()?;
        if matches!(c.next_packet()?, Some(Packet::Ready)) {
            break;
        }
    }
    let root = c.setup().unwrap().screens[0].root;
    let window = c.allocate_id().ok_or("XID exhausted")?;
    c.create_window(window, root)?;
    c.select_input(window, (1 << 17) | (1 << 21) | 1)?;
    c.configure_window(window, 12, &[64, 48])?;
    let gc = c.allocate_id().ok_or("XID exhausted")?;
    let depth = c.setup().unwrap().screens[0].depth;
    let kind = env::var("WM_BENCH_CONTENT").unwrap_or_else(|_| "terminal".into());
    let mut pixels = Vec::new();
    crate::content::draw(&mut pixels, &kind, 64, 96, crate::content::seed()?, "rgb")?;
    c.flush()?;
    // CreateGC with an empty value mask uses the server defaults.
    let mut request = vec![55, 0, 4, 0];
    for v in [gc, window, 0] {
        request.extend(v.to_le_bytes());
    }
    mode.write_all(&request)?;
    let mut offset = 0;
    c.map_window(window)?;
    println!("connect {start}");
    let mut measured = false;
    loop {
        match event(&mut c)? {
            Event::Map { window: w, .. } if window == w => {
                paint(&mut mode, w, gc, depth, 0, &pixels[..64 * 48 * 4])?;
            }
            Event::Focus {
                window: w,
                entered: true,
            } if w == window => {
                println!("enter");
                if workload == "properties" && !measured {
                    measured = true;
                    let mut line = String::new();
                    io::stdin().read_line(&mut line)?;
                    if line.trim() != "start" {
                        return Err("expected start".into());
                    }
                    for i in 0..n {
                        let class = if i % 2 == 0 {
                            b"wm-bench\0BenchA\0"
                        } else {
                            b"wm-bench\0BenchB\0"
                        };
                        // WM_CLASS is core atom 67. A refused tiled resize returns
                        // ConfigureNotify after the WM has dispatched this update.
                        c.change_property(w, 67, 31, 8, class)?;
                        c.configure_window(w, 4, &[17])?;
                        loop {
                            if matches!(event(&mut c)?,Event::Configure{window,synthetic:true,..} if window==w)
                            {
                                break;
                            }
                        }
                    }
                    println!("done");
                }
            }
            Event::Key { pressed: true, .. } => {
                println!("key {}", monotonic_ns());
                offset = (offset + 16) % 80;
                paint(
                    &mut mode,
                    window,
                    gc,
                    depth,
                    16,
                    &pixels[offset * 256..(offset + 16) * 256],
                )?;
            }
            _ => {}
        }
    }
}
