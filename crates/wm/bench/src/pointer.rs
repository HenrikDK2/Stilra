use super::*;
use wayland_client::protocol::wl_pointer::ButtonState;
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};
delegate_noop!(State: ignore ZwlrVirtualPointerManagerV1);
delegate_noop!(State: ignore ZwlrVirtualPointerV1);

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
pub fn run(args: &[String]) -> Result<()> {
    let conn = private_connection()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let manager = globals.bind::<ZwlrVirtualPointerManagerV1, _, _>(&q, 1..=1, ())?;
    let pointer = manager.create_virtual_pointer(None, &q, ());
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(&q, 1..=1, ())?;
    let keys = globals
        .bind::<ZwpVirtualKeyboardManagerV1, _, _>(&q, 1..=1, ())?
        .create_virtual_keyboard(&seat, &q, ());
    let size = env::var("WM_BENCH_SIZE").unwrap_or_else(|_| "320x240".into());
    let (w, h) = size.split_once('x').ok_or("expected WxH")?;
    let (w, h) = (w.parse()?, h.parse()?);
    let mut send = |line: &str| -> Result<()> {
        let words: Vec<_> = line.split_whitespace().collect();
        let ns = monotonic_ns();
        let ms = (ns / 1_000_000) as u32;
        let motion = |x: &str, y: &str| -> Result<()> {
            pointer.motion_absolute(ms, x.parse()?, y.parse()?, w, h);
            Ok(())
        };
        let button = |name: &str| -> Result<u32> {
            match name {
                "left" => Ok(272),
                "right" => Ok(273),
                _ => Err("expected left or right".into()),
            }
        };
        match words.as_slice() {
            ["move", x, y] => motion(x, y)?,
            ["button", name, edge] => pointer.button(
                ms,
                button(name)?,
                match *edge {
                    "down" => ButtonState::Pressed,
                    "up" => ButtonState::Released,
                    _ => return Err("expected down or up".into()),
                },
            ),
            ["drag", name, x, y] => {
                motion(x, y)?;
                keys.modifiers(64, 0, 0, 0);
                pointer.button(ms, button(name)?, ButtonState::Pressed);
                keys.modifiers(0, 0, 0, 0);
            }
            _ => {
                return Err(
                    "pointer move X Y | button left|right down|up | drag left|right X Y".into(),
                );
            }
        }
        pointer.frame();
        queue.roundtrip(&mut State)?;
        println!("{ns}");
        Ok(())
    };
    if args.is_empty() {
        println!("ready");
        for line in io::stdin().lock().lines() {
            send(&line?)?;
        }
    } else {
        send(&args.join(" "))?;
    }
    Ok(())
}
