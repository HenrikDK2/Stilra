//! TIFF decode throughput per compression. Run side by side with `just bench stilra-image`.

use stilra_image::decode;
use stilra_microbench::{Bench, black_box};

#[path = "../tests/tiff_fixture/mod.rs"]
#[expect(dead_code, reason = "the fixture serves more tests than this bench")]
mod tiff_fixture;

use tiff_fixture::{Compression, Spec, build};

fn main() {
    let mut bench = Bench::from_args();
    let size = (2048, 2048);
    let raw: Vec<u8> = (0..size.0 * size.1 * 3)
        .map(|index| (index % 251 / 3 * 3) as u8)
        .collect();

    for (name, compression) in [
        ("none", Compression::None),
        ("packbits", Compression::PackBits),
        ("lzw", Compression::Lzw),
        ("deflate", Compression::Deflate),
    ] {
        let spec = Spec {
            compression,
            size,
            strip_rows: 64,
            ..Spec::default()
        };
        let file = build(&spec, &raw);

        bench.run(&format!("tiff_decode/{name}-2048x2048"), || {
            decode(black_box(&file)).unwrap()
        });
    }
}
