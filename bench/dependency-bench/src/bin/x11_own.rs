use dependency_bench::run;
use std::os::unix::net::UnixStream;
use stilra_x11::{Connection, Packet};

fn pump(c: &mut Connection, want_reply: bool) {
    loop {
        c.flush().unwrap();
        let _ = c.read();
        loop {
            match c.next_packet().unwrap() {
                Some(Packet::Reply(_)) if want_reply => return,
                Some(Packet::Ready) if !want_reply => return,
                Some(_) => {}
                None => break,
            }
        }
    }
}

fn connect(display: &str) -> Connection {
    let mut c = Connection::new(
        UnixStream::connect(format!("/tmp/.X11-unix/X{display}")).unwrap(),
        None,
    )
    .unwrap();
    pump(&mut c, false);
    c
}

fn main() {
    let display = std::env::var("BENCH_X_DISPLAY").unwrap_or("97".into());
    run("own x11-connect-setup-x20", || {
        (0..connects())
            .map(|_| connect(&display).setup().is_some() as usize)
            .sum::<usize>()
    });
    let mut c = connect(&display);
    run("own x11-roundtrip-get_input_focus-x20000", || {
        for _ in 0..20_000 {
            c.get_input_focus();
            pump(&mut c, true);
        }
    });
    let root = c.setup().unwrap().screens[0].root;
    run(
        "own x11-pipelined-get_geometry-x20000 (batches of 100)",
        || {
            for _ in 0..200 {
                for _ in 0..100 {
                    c.get_geometry(root);
                }
                c.flush().unwrap();
                let mut replies = 0;
                while replies < 100 {
                    let _ = c.read();
                    while let Some(p) = c.next_packet().unwrap() {
                        if matches!(p, Packet::Reply(_)) {
                            replies += 1;
                        }
                    }
                }
            }
        },
    );
}

fn connects() -> usize {
    std::env::var("BENCH_CONNECTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20)
}
