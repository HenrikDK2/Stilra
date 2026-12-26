//! Tiny hostile headers claiming 64 Mpixel (256 MiB) images must fail before allocating.

mod tiff_fixture;

#[path = "tiff_fixture/patch.rs"]
mod patch;
use patch::patch_tag;
use stilra_image::{Image, Png, decode};
use stilra_test::AllocationProbe;
use tiff_fixture::{Compression, Spec, build};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

const MAX_ALLOC: usize = 2 << 20;

fn assert_rejected_cheaply(label: &str, bytes: &[u8]) {
    AllocationProbe::reset();
    let result = decode(bytes);
    let largest = AllocationProbe::largest().unwrap_or(0);
    assert!(result.is_err(), "{label}: expected Err, got Ok");
    assert!(
        largest <= MAX_ALLOC,
        "{label}: single allocation {largest} bytes exceeded {MAX_ALLOC} bytes"
    );
}

fn png_bomb() -> Vec<u8> {
    let image = Image {
        width: 1,
        height: 1,
        pixels: vec![0xff00_0000],
    };
    let mut png = Png::encode(&image).unwrap();
    // Patch IHDR width/height (bytes 16..24) to 8192 x 8192 and recompute IHDR CRC.
    png[16..20].copy_from_slice(&8192u32.to_be_bytes());
    png[20..24].copy_from_slice(&8192u32.to_be_bytes());
    let crc = crc32(&png[12..29]);
    png[29..33].copy_from_slice(&crc.to_be_bytes());
    png
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn gif_bomb() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&8192u16.to_le_bytes()); // logical width
    out.extend_from_slice(&8192u16.to_le_bytes()); // logical height
    out.push(0x80); // 2-entry global color table
    out.push(0); // background
    out.push(0); // aspect
    out.extend_from_slice(&[0, 0, 0, 255, 255, 255]); // palette
    out.push(0x2c); // image descriptor
    out.extend_from_slice(&0u16.to_le_bytes()); // left
    out.extend_from_slice(&0u16.to_le_bytes()); // top
    out.extend_from_slice(&8192u16.to_le_bytes()); // frame width
    out.extend_from_slice(&8192u16.to_le_bytes()); // frame height
    out.push(0); // flags
    out.push(2); // LZW min code size
    out.push(0); // empty sub-block terminator
    out
}

fn bmp_rle_bomb(compression: u32, depth: u16) -> Vec<u8> {
    let mut out = Vec::new();
    let header_len = 14 + 40 + 4;
    let total_len = header_len + 2;
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(total_len as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(header_len as u32).to_le_bytes());
    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&8192i32.to_le_bytes()); // width
    out.extend_from_slice(&8192i32.to_le_bytes()); // height
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&depth.to_le_bytes()); // bpp
    out.extend_from_slice(&compression.to_le_bytes()); // RLE8=1 or RLE4=2
    out.extend_from_slice(&2u32.to_le_bytes()); // image size
    out.extend_from_slice(&0u32.to_le_bytes()); // x ppm
    out.extend_from_slice(&0u32.to_le_bytes()); // y ppm
    out.extend_from_slice(&1u32.to_le_bytes()); // colors used
    out.extend_from_slice(&0u32.to_le_bytes()); // important colors
    out.extend_from_slice(&[0, 0, 0, 0]); // 1 palette entry
    out.extend_from_slice(&[0x00, 0x01]); // End-of-Bitmap
    out
}

fn webp_bomb() -> Vec<u8> {
    let mut webp = include_bytes!("images/webp-lossless.webp").to_vec();
    // VP8L bitstream header at offset 21..25: 14-bit (width-1), 14-bit (height-1), 1-bit alpha.
    let bits = 8191u32 | (8191u32 << 14) | (1u32 << 28);
    webp[21..25].copy_from_slice(&bits.to_le_bytes());
    webp
}

#[test]
fn tiny_hostile_image_bombs_are_rejected_without_allocating_pixel_plane() {
    for compression in [
        Compression::None,
        Compression::PackBits,
        Compression::Lzw,
        Compression::Deflate,
    ] {
        let spec = Spec {
            compression,
            strip_rows: 1,
            size: (2048, 1),
            ..Spec::default()
        };
        let mut tiff = build(&spec, &vec![0; 2048 * 3]);
        patch_tag(&mut tiff, 256, 8192);
        patch_tag(&mut tiff, 257, 8192);
        patch_tag(&mut tiff, 278, 8192);
        assert_rejected_cheaply("single-strip TIFF bomb", &tiff);
    }

    assert_rejected_cheaply("PNG bomb", &png_bomb());
    assert_rejected_cheaply("GIF bomb", &gif_bomb());
    assert_rejected_cheaply("BMP RLE8 bomb", &bmp_rle_bomb(1, 8));
    assert_rejected_cheaply("BMP RLE4 bomb", &bmp_rle_bomb(2, 4));
    assert_rejected_cheaply("WebP bomb", &webp_bomb());
}

#[test]
fn large_scalar_and_inconsistent_strip_counts_do_not_allocate_tag_vectors() {
    for tag in [256u16, 273] {
        let mut file = build(&Spec::default(), &tiff_fixture::samples(3));
        let ifd = u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize;
        let entry = file[ifd + 2..]
            .as_chunks_mut::<12>()
            .0
            .iter_mut()
            .find(|e| e[..2] == tag.to_le_bytes())
            .unwrap();
        entry[2..4].copy_from_slice(&4u16.to_le_bytes());
        entry[4..8].copy_from_slice(&1_000_000u32.to_le_bytes());
        entry[8..12].copy_from_slice(&4096u32.to_le_bytes());
        file.resize(4096 + 4_000_000, 0);
        file[4096..4100].copy_from_slice(&5u32.to_le_bytes());
        AllocationProbe::reset();
        let result = decode(&file);
        assert!(AllocationProbe::largest().unwrap_or(0) < MAX_ALLOC);
        if tag == 256 {
            assert_eq!(result.unwrap().width, 5);
        } else {
            assert_eq!(result.err(), Some("inconsistent tiff unit count"));
        }
    }
}

#[test]
fn thin_reductions_use_bounded_scratch() {
    use stilra_image::{Mode, render_with_workers};
    for (width, height) in [(1, 262144), (262144, 1)] {
        let image = Image {
            width,
            height,
            pixels: vec![0xff123456; width * height],
        };
        AllocationProbe::reset();
        let output = render_with_workers(Some(&image), 1, 1, Mode::Stretch, 0, 1).unwrap();
        let peak = AllocationProbe::largest().unwrap();
        assert_eq!(output, [0xff123456]);
        assert!(peak < 65536, "{peak}");
    }
}
