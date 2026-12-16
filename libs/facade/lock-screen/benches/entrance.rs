//! CPU per lock-screen frame at 1920x1080: settled, mid-entrance and mid-exit.
//! Run with `just bench stilra-lock-screen`.

use std::hint::black_box;
use stilra_app::{OutputMemory, Size, text_field::Credential};
use stilra_lock_screen::{Backdrop, Identity, Painting, Screen, View, motion::Levels};
use stilra_microbench::Bench;
use stilra_time::LocalTime;

fn main() {
    let mut bench = Bench::from_args();
    let size = Size::new(1920, 1080);
    let (mut memory, _file) = OutputMemory::new(size.area() * 4).expect("output memory");
    let mut painting = Painting::for_greeter();
    let mut screen = Screen::default();
    let identity = Identity {
        name: "alice".into(),
        picture: None,
    };
    let time = LocalTime::now();
    let edit = Credential::field(64);
    let cases = [
        ("settled", Levels::SETTLED),
        (
            "entering",
            Levels {
                clock: 0.8,
                card: 0.5,
                chrome: 0.2,
                leaving: false,
            },
        ),
        (
            "leaving",
            Levels {
                clock: 0.6,
                card: 0.6,
                chrome: 0.6,
                leaving: true,
            },
        ),
    ];

    for (name, levels) in cases {
        let view = View {
            identity: &identity,
            time: &time,
            edit: &edit,
            focused: true,
            caps: false,
            note: None,
            failed: false,
            shake: 0,
            pop: 1.0,
            levels,
        };

        bench.run(&format!("lock/frame-1080p-{name}"), || {
            screen.draw(
                size,
                &mut memory,
                &mut painting,
                black_box(&view),
                |_, _| Backdrop::Solid(0x20_30_40),
            );
        });
    }
}
