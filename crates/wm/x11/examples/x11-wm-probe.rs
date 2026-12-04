#![forbid(unsafe_code)]
mod support;
use std::{env, io, os::unix::net::UnixStream, process::Command};
use support::Driver;
use wm_x11::{Event, ROOT_EVENTS};
#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let mut live = false;
    let mut display = None;
    for arg in args.by_ref() {
        if arg == "--allow-live" {
            live = true
        } else if display.replace(arg).is_some() {
            return Err(io::Error::other("expected one display"));
        }
    }
    let display =
        display.ok_or_else(|| io::Error::other("usage: x11-wm-probe :N [--allow-live]"))?;
    let n = display
        .strip_prefix(':')
        .and_then(|n| n.parse::<u16>().ok())
        .ok_or_else(|| io::Error::other("expected local :N display"))?;
    if n == 0 && !live {
        return Err(io::Error::other("display :0 requires --allow-live"));
    }
    let auth = Command::new("xauth").args(["list", &display]).output();
    let cookie = auth
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            s.lines().find_map(|line| {
                let mut f = line.split_whitespace();
                f.next()?;
                if f.next()? != "MIT-MAGIC-COOKIE-1" {
                    return None;
                }
                let hex = f.next()?.as_bytes();
                if hex.len() != 32 {
                    return None;
                }
                hex.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok())
                    .collect::<Option<Vec<_>>>()
            })
        });
    let mut d = Driver::new(
        UnixStream::connect(format!("/tmp/.X11-unix/X{n}"))?,
        cookie.as_deref(),
    )?;
    let root = d.c.setup().unwrap().screens[0].root;
    d.c.select_input(root, ROOT_EVENTS)?;
    let a = d.atoms()?;
    let owner =
        d.c.allocate_id()
            .ok_or_else(|| io::Error::other("no XIDs"))?;
    d.c.create_window(owner, root)?;
    let seq = a.acquire(&mut d.c, owner, 0)?;
    if d.reply(seq, |r| Ok(r.id()))? != owner {
        return Err(io::Error::other("WM selection unavailable"));
    }
    a.announce(&mut d.c, root, owner, 0)?;
    a.publish(
        &mut d.c,
        root,
        owner,
        "wm-x11 probe",
        &[a.check, a.net_name, a.active],
    )?;
    loop {
        match d.event()? {
            Event::MapRequest { window, .. } => {
                let seq = a.read(&mut d.c, window, a.class)?;
                let class = d.reply(seq, |r| {
                    Ok(r.property()?
                        .class()
                        .map(|(_, c)| String::from_utf8_lossy(c).into_owned())
                        .unwrap_or_default())
                })?;
                let mut title = String::new();
                for atom in [a.net_name, a.name] {
                    let seq = a.read(&mut d.c, window, atom)?;
                    title = d.reply(seq, |r| {
                        Ok(String::from_utf8_lossy(r.property()?.data).into_owned())
                    })?;
                    if !title.is_empty() {
                        break;
                    }
                }
                let seq = a.read(&mut d.c, window, a.window_type)?;
                let kind = d.reply(seq, |r| {
                    Ok(r.property()?.words().and_then(|mut v| v.next()))
                })?;
                let kind = if let Some(atom) = kind {
                    let seq = d.c.get_atom_name(atom)?;
                    d.reply(seq, |r| {
                        Ok(String::from_utf8_lossy(r.atom_name()?).into_owned())
                    })?
                } else {
                    "normal".into()
                };
                println!("{window:#x} class={class} title={title} type={kind}");
                d.c.map_window(window)?;
                d.c.set_input_focus(window, 0)?;
                a.set_active(&mut d.c, root, window)?;
            }
            Event::ConfigureRequest {
                window,
                mask,
                geometry: g,
                sibling,
                stack_mode,
                ..
            } => {
                let all = [
                    g.x as u32,
                    g.y as u32,
                    g.width.into(),
                    g.height.into(),
                    g.border.into(),
                    sibling,
                    stack_mode.into(),
                ];
                let mut values = [0; 7];
                let mut n = 0;
                for (i, v) in all.into_iter().enumerate() {
                    if mask & (1 << i) != 0 {
                        values[n] = v;
                        n += 1
                    }
                }
                d.c.configure_window(window, mask, &values[..n])?;
            }
            _ => {}
        }
    }
}
