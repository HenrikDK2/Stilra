//! Mixed and shrinking layers keep their pixels while reusing suitable storage.
use super::*;

fn layer_frame(canvas: &mut Canvas, area: Area, color: [f32; 4]) {
    let mut uploads = canvas.uploads().unwrap();
    let mut layer = uploads.layer(area).unwrap();
    layer.overwrite(area, color).unwrap();
    let layer = layer.finish();
    let mut paint = uploads.paint().unwrap();
    paint.layer_image(&layer, FULL, 1.).unwrap();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
}

#[test]
fn small_layers_stop_refreshing_oversized_storage() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let large = Area {
        width: 5120,
        height: 1440,
        ..FULL
    };
    layer_frame(&mut canvas, large, RED);
    let initial = canvas.memory().effect_allocations[0];
    let mut capacities = Vec::new();
    for frame in 0..40 {
        layer_frame(&mut canvas, FULL, if frame % 2 == 0 { GREEN } else { BLUE });
        capacities.push(canvas.memory().effect_allocations[0]);
        let expected = if frame % 2 == 0 {
            [0, 255, 0, 255]
        } else {
            [255, 0, 0, 255]
        };
        assert!(
            canvas
                .dump()
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == expected)
        );
    }
    let final_bytes = *capacities.last().unwrap();
    eprintln!(
        "effect shrink: initial={initial}, transition_peak={}, settled={final_bytes}",
        capacities.iter().max().unwrap()
    );
    assert!(final_bytes < initial / 4);
    assert!(capacities.windows(2).all(|pair| pair[1] <= pair[0]));
    assert!(capacities[32..].iter().all(|&bytes| bytes == final_bytes));
}

fn pair_frame(canvas: &mut Canvas, areas: [Area; 2]) {
    let mut uploads = canvas.uploads().unwrap();
    let mut first = uploads.layer(areas[0]).unwrap();
    first.overwrite(areas[0], GREEN).unwrap();
    let first = first.finish();
    let mut second = uploads.layer(areas[1]).unwrap();
    second.overwrite(areas[1], RED).unwrap();
    let second = second.finish();
    let mut paint = uploads.paint().unwrap();
    paint.layer_image(&first, stripe(0), 1.).unwrap();
    paint
        .layer_image(
            &second,
            Area {
                x: 32,
                width: 64,
                ..FULL
            },
            1.,
        )
        .unwrap();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
    for (index, p) in canvas.dump().unwrap().as_chunks::<4>().0.iter().enumerate() {
        let expected = if index % (FULL.width as usize) < 32 {
            [0, 255, 0, 255]
        } else {
            [0, 0, 255, 255]
        };
        assert_eq!(*p, expected);
    }
}

#[test]
fn mixed_layer_sizes_keep_the_smaller_fit_available() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let small = Area {
        width: 128,
        height: 64,
        ..FULL
    };
    let large = Area {
        width: 256,
        height: 128,
        ..FULL
    };
    pair_frame(&mut canvas, [large, small]);
    let initial = canvas.memory().effect_allocations[0];
    let mut peak = initial;
    for _ in 0..40 {
        pair_frame(&mut canvas, [small, large]);
        peak = peak.max(canvas.memory().effect_allocations[0]);
    }
    let settled = canvas.memory().effect_allocations[0];
    eprintln!("effect mixed: initial={initial}, peak={peak}, settled={settled}");
    assert_eq!(
        peak, initial,
        "both existing images must satisfy the next frame"
    );
    assert_eq!(settled, initial);
}
