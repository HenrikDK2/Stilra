//! Solid X11 surface with receive-side timestamps on the private benchmark display.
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

#[expect(
    clippy::excessive_nesting,
    reason = "quality backlog: flatten nested branches"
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
    let mode = socket.try_clone()?;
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
    c.background_pixel(window, 0x557799)?;
    c.map_window(window)?;
    println!("connect {start}");
    let mut measured = false;
    loop {
        match event(&mut c)? {
            Event::Map { window: w, .. } if window == w => {
                c.clear_window(w)?;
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
            Event::Key { pressed: true, .. } => println!("key {}", monotonic_ns()),
            _ => {}
        }
    }
}
