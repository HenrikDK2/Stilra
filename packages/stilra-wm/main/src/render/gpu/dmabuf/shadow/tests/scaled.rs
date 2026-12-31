//! A shadow drawn at another size than its buffer.
use super::*;
use stilra_sys_vulkan::vk::SteppedColor as _;

/// Draws `bytes`, an eight-bit image of `size`, converted into a shadow of `physical` pixels.
fn gpu_scaled(
    graphics: &Rc<QuadPipelines>,
    bytes: &[u8],
    size: (i32, i32),
    physical: (i32, i32),
    color: &shaders::Color,
) -> Vec<u8> {
    let area = |(width, height): (i32, i32)| Area {
        x: 0,
        y: 0,
        width: width as u32,
        height: height as u32,
    };
    let (full, target) = (area(size), area(physical));
    let mut canvas = Canvas::new(graphics.clone(), target.width, target.height).unwrap();
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .linear_texture(1, full.width, full.height, true)
        .unwrap();
    uploads.write(1, full, bytes, &[]).unwrap();
    uploads
        .shadow_target(2, target.width, target.height)
        .unwrap();
    uploads.convert(1, 2, color).unwrap();
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(target, [0.; 4]).unwrap();
    paint.blit(2, target, target, 1.).unwrap();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
    canvas.dump().unwrap()
}

/// The CPU path resamples the buffer to whole codes, then converts them. The GPU filters
/// while it converts, without that loss, which the steep HDR curves enlarge near black. The
/// CPU drops the fraction once per axis (`scale::bilinear`), so its codes are up to two low,
/// and positions of 1/256 pixel add less than one. Each GPU pixel must be what the CPU
/// converts from codes within that error.
#[stilra_unit::test]
fn a_scaled_gpu_shadow_matches_the_cpu_path() {
    let device = match Device::open(0) {
        Ok(device) => device,
        Err(error) => return eprintln!("skipped: no Vulkan device: {error}"),
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let size = (127, 48);
    // Smooth ramps with hard vertical strokes, as text has.
    let bytes: Vec<u8> = (0..size.1)
        .flat_map(|y| (0..size.0).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let ink = if x % 9 == 4 { 40 } else { 0 };
            [
                (60 + x - ink) as u8,
                (70 + y * 2 - ink) as u8,
                (100 + (x + y) / 2 - ink) as u8,
                255,
            ]
        })
        .collect();

    let default_white = ColorDescription::default().luminance.reference_white;
    for source in [pq(), hlg()] {
        let rows =
            Transform::from_surface(&source, &ColorDescription::default(), Options::default())
                .rows();
        let color = transform(&source, true, false, default_white);

        // One pixel narrower, then the output scales 1.0, 1.15, 1.25, 1.5 and 2.0.
        for physical in [
            (126, 48),
            (127, 48),
            (146, 55),
            (159, 60),
            (190, 72),
            (254, 96),
        ] {
            let placement = placed((0, 0, size.0, size.1), physical);
            let mut scaled = vec![0; (physical.0 * physical.1 * 4) as usize];
            crate::scale::resample::resample(
                &crate::scale::resample::Source {
                    pixels: &bytes,
                    width: size.0,
                    height: size.1,
                    ten_bit: false,
                },
                &placement,
                &mut scaled,
                (0, 0, physical.0, physical.1),
            );
            let words = |bytes: &[u8]| -> Vec<u32> {
                let pixels = bytes.as_chunks::<4>().0.iter();
                pixels.map(|pixel| u32::from_le_bytes(*pixel)).collect()
            };
            let scaled = words(&scaled);
            let drawn = words(&gpu_scaled(&graphics, &bytes, size, physical, &color));
            assert_eq!(drawn.len(), scaled.len());
            // Pixels outside their range so far. A range only grows, so one inside is done.
            let mut outside: Vec<(usize, [u8; 4], [u8; 4])> = (0..scaled.len())
                .map(|index| (index, [255; 4], [0; 4]))
                .collect();

            // Every step once, starting with the same error in all channels: that settles most.
            for step in (0..64).map(|step| step * 21 % 64) {
                let nudge = [step % 4, step / 4 % 4, step / 16, 1].map(|by| by as i16 - 1);
                let near: Vec<u32> = outside
                    .iter()
                    .map(|(index, ..)| {
                        let mut pixel = scaled[*index].to_le_bytes();
                        for (code, by) in pixel.iter_mut().zip(nudge) {
                            *code = (i16::from(*code) + by).clamp(0, 255) as u8;
                        }
                        u32::from_le_bytes(pixel)
                    })
                    .collect();
                let mut converted = vec![0; near.len()];
                rows.argb8888(&near, &mut converted, true);
                let mut converted = converted.iter();

                outside.retain_mut(|(index, low, high)| {
                    let word = converted.next().unwrap().to_le_bytes();
                    *low = std::array::from_fn(|channel| low[channel].min(word[channel]));
                    *high = std::array::from_fn(|channel| high[channel].max(word[channel]));
                    let codes = drawn[*index].to_le_bytes().into_iter();
                    let ranges = low.iter().zip(high.iter());
                    !codes.zip(ranges).all(|(code, (low, high))| {
                        (low.saturating_sub(1)..=high.saturating_add(1)).contains(&code)
                    })
                });
            }

            assert!(
                outside.is_empty(),
                "{:?} at {physical:?}: {} pixels are out of range; the first (index, low, high) \
                 is {:?}, drawn as {:?}",
                source.transfer,
                outside.len(),
                outside[0],
                drawn[outside[0].0].to_le_bytes(),
            );
        }
    }
}

/// Where a crop is drawn: the whole buffer around it, so the crop fills the image.
#[stilra_unit::test]
fn a_cropped_buffer_is_drawn_around_its_crop() {
    let mut image = Image::unmapped_for_test();
    image.format = *b"AR30";
    (image.width, image.height) = (1261, 1440);
    let area = |crop, physical| {
        crate::commit::scaled::sampling::converted_area(&image, placed(crop, physical), (10, 20))
    };
    let rect = wm_core::layout::Rect::new;

    assert_eq!(
        area((0, 0, 1260, 1440), (1260, 1440)),
        rect(10, 20, 1261, 1440)
    );
    assert_eq!(
        area((1, 3, 1200, 1400), (1200, 1400)),
        rect(9, 17, 1261, 1440)
    );
    assert_eq!(
        area((0, 0, 1261, 1440), (2522, 2880)),
        rect(10, 20, 2522, 2880)
    );
}

/// Ten-bit images are scaled without filtering, with the texels the CPU path picks: exactly
/// those, also where a pixel center falls halfway between two.
#[stilra_unit::test]
fn a_scaled_ten_bit_shadow_picks_the_texels_of_the_cpu_path() {
    let device = match Device::open(0) {
        Ok(device) => device,
        Err(error) => return eprintln!("skipped: no Vulkan device: {error}"),
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let (width, height) = (WIDTH as i32, HEIGHT as i32);
    let bytes: Vec<u8> = words(false)
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect();
    let to_words = |bytes: &[u8]| -> Vec<u32> {
        let pixels = bytes.as_chunks::<4>().0.iter();
        pixels.map(|pixel| u32::from_le_bytes(*pixel)).collect()
    };
    let area = |width, height| Area {
        x: 0,
        y: 0,
        width,
        height,
    };

    for physical in [(32, 24), (63, 47), (74, 55), (80, 60), (96, 72), (128, 96)] {
        let mut scaled = vec![0; (physical.0 * physical.1 * 4) as usize];
        crate::scale::resample::resample(
            &crate::scale::resample::Source {
                pixels: &bytes,
                width,
                height,
                ten_bit: true,
            },
            &placed((0, 0, width, height), physical),
            &mut scaled,
            (0, 0, physical.0, physical.1),
        );
        let default_white = ColorDescription::default().luminance.reference_white;
        let expected = cpu(&pq(), &to_words(&scaled), false, default_white);

        let target = area(physical.0 as u32, physical.1 as u32);
        let mut canvas = Canvas::new(graphics.clone(), target.width, target.height).unwrap();
        let mut uploads = canvas.uploads().unwrap();
        uploads
            .texture_as(1, WIDTH, HEIGHT, false, Format::AR30)
            .unwrap();
        uploads.write(1, area(WIDTH, HEIGHT), &bytes, &[]).unwrap();
        uploads
            .shadow_target(2, target.width, target.height)
            .unwrap();
        let color = transform(&pq(), false, false, default_white).stepped(target);
        uploads.convert(1, 2, &color).unwrap();
        let mut paint = uploads.paint().unwrap();
        paint.overwrite(target, [0.; 4]).unwrap();
        paint.blit(2, target, target, 1.).unwrap();
        drop(paint.submit().unwrap());
        canvas.completed().unwrap();
        let drawn = to_words(&canvas.dump().unwrap());
        assert_eq!(drawn.len(), expected.len());
        let differ = drawn
            .iter()
            .zip(&expected)
            .filter(|(a, b)| worst(&[**a], &[**b]).0 > 1)
            .count();
        assert_eq!(differ, 0, "{physical:?}: of {} pixels", drawn.len());
    }
}
