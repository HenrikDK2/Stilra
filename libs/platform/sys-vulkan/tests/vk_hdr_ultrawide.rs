//! SDR windows on an ultrawide HDR output. Compare the output attachment itself,
//! before any KMS or monitor processing, with and without retained content.
use std::rc::Rc;
use stilra_sys_vulkan::shaders::{Color, OPAQUE};
use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

const OUTPUT: Area = Area {
    x: 0,
    y: 0,
    width: 5120,
    // The center strip keeps the dither phase and limits software raster time.
    // Set to 1440 to repeat the full monitor readback.
    height: 128,
};
const CENTER: i32 = OUTPUT.height as i32 / 2;
const WINDOW: Area = Area {
    x: 0,
    y: 0,
    width: 512,
    height: 384,
};
// Keep the same phase of the 16×16 dither tile. The last window crosses x=4096.
const LEFTS: [i32; 3] = [640, 2304, 3968];

fn damage(x: i32) -> Area {
    Area {
        x: x + 157,
        y: CENTER - 53,
        width: 183,
        height: 97,
    }
}

// Gamma 2.2 SDR at 203 nits, BT.709 to BT.2020 PQ.
const FRAME: Color = Color {
    rows: [
        [0.6274, 0.3293, 0.0433, 0.],
        [0.0691, 0.9195, 0.0114, 0.],
        [0.0164, 0.0880, 0.8956, 0.],
    ],
    src: [203., 203., 1., 0.],
    dst: [203., 10000., 1., 0.],
    src_y: [0.2126, 0.7152, 0.0722],
    src_tf: 3 | OPAQUE,
    dst_y: [0.2627, 0.6780, 0.0593],
    dst_tf: 1,
    tone: [0.; 4],
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Rest,
    Hover,
    Popup,
}

fn draw(canvas: &mut Canvas, event: Event, partial: bool) -> Vec<u8> {
    let mut uploads = canvas.uploads().unwrap();
    if uploads
        .texture(1, WINDOW.width, WINDOW.height, false)
        .unwrap()
    {
        let row: Vec<_> = (0..WINDOW.width)
            .flat_map(|x| [x as u8, 128, 192, 255])
            .collect();
        uploads
            .write(1, WINDOW, &row.repeat(WINDOW.height as usize), &[])
            .unwrap();
    }

    let mut paint = uploads.paint();
    if !partial {
        paint.overwrite(OUTPUT, [0., 0., 0., 1.]).unwrap();
    }

    for x in LEFTS {
        let viewport = Area {
            x,
            y: CENTER - WINDOW.height as i32 / 2,
            ..WINDOW
        };
        let clip = if partial {
            damage(x)
        } else {
            Area {
                y: viewport.y.max(0),
                height: WINDOW.height.min(OUTPUT.height),
                ..viewport
            }
        };

        paint.blit(1, viewport, clip, 1.).unwrap();
        let patch = Area {
            width: 149,
            height: 78,
            ..damage(x)
        };
        match event {
            Event::Rest => (),
            Event::Hover => paint.fill(patch, [0.25; 4]).unwrap(),
            Event::Popup => paint.fill(patch, [0.1, 0.2, 0.3, 0.8]).unwrap(),
        }
    }

    // Exercise both the single-pass opaque path and the separate light/encode passes.
    let mut light = if partial && event != Event::Popup {
        paint.light_encoded().unwrap()
    } else {
        paint.light().unwrap()
    };

    let clips = LEFTS.map(damage);
    let regions = if partial { &clips[..] } else { &[OUTPUT][..] };
    for &clip in regions {
        light.frame(clip, &FRAME).unwrap();
    }

    let fence = light
        .submit(
            regions.iter().copied(),
            None,
            (&FRAME, &[]),
            std::iter::empty(),
        )
        .unwrap();
    canvas.completed().unwrap();
    drop(fence);
    canvas.dump_codes().unwrap().expect("PQ codes")
}

fn rgb(codes: &[u8], x: i32) -> [u32; 3] {
    let offset = 4 * ((CENTER - 20) as u32 * OUTPUT.width + x as u32) as usize;
    let word = u32::from_le_bytes(codes[offset..offset + 4].try_into().unwrap());
    [20, 10, 0].map(|shift| (word >> shift) & 1023)
}

#[test]
fn unchanged_sdr_pixels_keep_their_pq_codes_across_the_output() {
    let device = match Device::open(0) {
        Ok(device) => device,
        Err(error) => return eprintln!("skipped: {error}"),
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, OUTPUT.width, OUTPUT.height).unwrap();
    let baseline = draw(&mut canvas, Event::Rest, false);

    for event in [Event::Hover, Event::Popup, Event::Rest] {
        let incremental = draw(&mut canvas, event, true);
        let full = draw(&mut canvas, event, false);
        assert!(
            incremental == full,
            "{event:?}: incremental and full frames differ"
        );
        for x in LEFTS {
            // One unchanged sample inside the scissor and another outside.
            for dx in [320, 400] {
                let expected = rgb(&baseline, LEFTS[0] + dx);
                assert_ne!(expected, [0; 3]);
                assert_eq!(rgb(&baseline, x + dx), expected);
                assert_eq!(rgb(&incremental, x + dx), expected, "{event:?} at {x}");
            }
            assert_eq!(
                rgb(&incremental, x + 208) == rgb(&baseline, x + 208),
                event == Event::Rest
            );
            eprintln!(
                "{event:?} at x={x}, unchanged inside {:?}, outside {:?}, patch {:?}",
                rgb(&incremental, x + 320),
                rgb(&incremental, x + 400),
                rgb(&incremental, x + 208)
            );
        }

        if event == Event::Rest {
            assert!(incremental == baseline, "popup removal left stale codes");
        }
    }
}
