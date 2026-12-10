use dependency_bench::run;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::ConnectionExt;
use x11rb::rust_connection::RustConnection;

fn main() {
    let display = std::env::var("BENCH_X_DISPLAY").unwrap_or("97".into());
    let name = format!(":{display}");
    run("lib x11rb-0.14.0 x11-connect-setup-x20", || {
        (0..connects())
            .map(|_| {
                RustConnection::connect(Some(&name))
                    .unwrap()
                    .0
                    .setup()
                    .roots
                    .len()
            })
            .sum::<usize>()
    });
    let (c, screen) = RustConnection::connect(Some(&name)).unwrap();
    run(
        "lib x11rb-0.14.0 x11-roundtrip-get_input_focus-x20000",
        || {
            for _ in 0..20_000 {
                c.get_input_focus().unwrap().reply().unwrap();
            }
        },
    );
    let root = c.setup().roots[screen].root;
    run(
        "lib x11rb-0.14.0 x11-pipelined-get_geometry-x20000 (batches of 100)",
        || {
            for _ in 0..200 {
                let cookies: Vec<_> = (0..connects())
                    .map(|_| c.get_geometry(root).unwrap())
                    .collect();
                for k in cookies {
                    k.reply().unwrap();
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
