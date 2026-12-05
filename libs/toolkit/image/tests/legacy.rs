use stilra_image::{Image, Png, decode, thumbnail::Tile};

#[path = "support/legacy.rs"]
mod samples;

use samples::{BLUE, GIF, GREEN, PALETTE, RED, bitfields, bmp, dib, ico, masked_icon, rle4, rle8};

fn gif_literals(width: u16, height: u16, flags: u8, indices: &[u8]) -> Vec<u8> {
    let mut gif = b"GIF87a".to_vec();
    gif.extend(width.to_le_bytes());
    gif.extend(height.to_le_bytes());
    gif.extend([0x80, 0, 0, 255, 0, 0, 0, 255, 0, 0x2c, 0, 0, 0, 0]);
    gif.extend(width.to_le_bytes());
    gif.extend(height.to_le_bytes());
    gif.extend([flags, 2]);
    let mut compressed = Vec::new();
    let mut bits = 0u16;
    let mut available = 0;

    for code in indices.iter().flat_map(|&index| [4, index]).chain([5]) {
        bits |= u16::from(code) << available;
        available += 3;

        if available >= 8 {
            compressed.push(bits as u8);
            bits >>= 8;
            available -= 8;
        }
    }

    if available > 0 {
        compressed.push(bits as u8);
    }

    for block in compressed.chunks(255) {
        gif.push(block.len() as u8);
        gif.extend(block);
    }

    gif.extend([0, 0x3b]);

    gif
}

#[test]
fn gif_first_frame_and_interlace() {
    let mut animated = GIF[..GIF.len() - 1].to_vec();
    animated.extend(&GIF[27..]);
    assert_eq!(decode(&animated).unwrap().pixels, [RED, RED, RED, 0]);
    let interlaced = gif_literals(1, 5, 0x40, &[0, 1, 1, 0, 1]);
    assert_eq!(
        decode(&interlaced).unwrap().pixels,
        [RED, RED, GREEN, GREEN, GREEN]
    );
    assert!(Tile::decode(GIF, (2, 1), 3).is_err());
}

#[test]
fn bmp_packed_rows_rle_and_masks() {
    let one_bit = bmp(&dib(3, 1, 1, 0, 0), &PALETTE[..8], &[0x40, 0, 0, 0]);
    let four_bit = bmp(&dib(3, 1, 4, 0, 3), PALETTE, &[0x01, 0x20, 0, 0]);
    let eight_bit = bmp(&dib(3, 1, 8, 0, 3), PALETTE, &[0, 1, 2, 0]);
    let rgb32 = bmp(&dib(1, 1, 32, 0, 0), &[], &[255, 0, 0, 0]);
    assert_eq!(decode(&one_bit).unwrap().pixels, [RED, GREEN, RED]);
    assert_eq!(decode(&four_bit).unwrap().pixels, [RED, GREEN, BLUE]);
    assert_eq!(decode(&eight_bit).unwrap().pixels, [RED, GREEN, BLUE]);
    assert_eq!(decode(&bitfields()).unwrap().pixels, [RED, GREEN, BLUE]);
    assert_eq!(decode(&rgb32).unwrap().pixels, [BLUE]);
    assert_eq!(
        decode(&rle4()).unwrap().pixels,
        [
            RED, GREEN, BLUE, RED, GREEN, GREEN, BLUE, GREEN, BLUE, GREEN
        ]
    );
    assert_eq!(
        decode(&rle8()).unwrap().pixels,
        [RED, GREEN, BLUE, RED, GREEN, RED, BLUE, BLUE, BLUE, BLUE]
    );
}

#[test]
fn ico_ranks_entries_and_premultiplies_alpha() {
    assert_eq!(decode(&masked_icon()).unwrap().pixels, [RED, 0]);
    let translucent = 0x8080_4020;
    let png = Png::encode(&Image {
        width: 2,
        height: 1,
        pixels: vec![translucent; 2],
    })
    .unwrap();
    let mut small = dib(1, 2, 32, 0, 0);
    small.extend([255, 0, 0, 255]);
    let mut same_size = dib(2, 2, 24, 0, 0);
    same_size.extend([255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    let icon = ico(&[((1, 1), &small), ((2, 1), &same_size), ((2, 1), &png)]);
    assert_eq!(decode(&icon).unwrap().pixels, [translucent; 2]);
    assert!(Tile::decode(&icon, (2, 1), 1).is_err());
    assert_eq!(
        *Tile::decode(&icon, (2, 1), 2).unwrap().pixels,
        [0x8040_2010; 2]
    );
}

#[test]
#[ignore = "one-pass decode benchmark"]
fn legacy_decode_throughput() {
    use std::{hint::black_box, time::Instant};

    let gif = gif_literals(1920, 1080, 0, &vec![0; 1920 * 1080]);
    let bitmap = bmp(&dib(1920, 1080, 24, 0, 0), &[], &vec![0; 1920 * 1080 * 3]);
    let png = Png::encode(&Image {
        width: 256,
        height: 256,
        pixels: (0..256 * 256).map(|index| 0xff00_0000 | index).collect(),
    })
    .unwrap();
    let icon = ico(&[((0, 0), &png)]);

    for (name, bytes) in [("GIF", gif), ("BMP", bitmap), ("ICO/PNG", icon)] {
        let start = Instant::now();
        let image = black_box(decode(black_box(&bytes)).unwrap());
        let elapsed = start.elapsed().as_secs_f64();
        assert_eq!(image.pixels.len(), image.width * image.height);
        println!(
            "{name}: {:.2} MB/s, {:.2} MP/s, {:.2} ms ({} input bytes)",
            bytes.len() as f64 / elapsed / 1e6,
            image.pixels.len() as f64 / elapsed / 1e6,
            elapsed * 1e3,
            bytes.len()
        );
    }
}
