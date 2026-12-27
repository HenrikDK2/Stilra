use super::*;
use wm_output::{outputs::pack, scale::Scale};

#[test]
fn one_pixel_motion_crosses_a_shared_output_edge() {
    for (position, start, step, expected) in [
        ((800, 0), (799., 10.), (1., 0.), (800., 15.)),
        ((0, 600), (10., 599.), (0., 1.), (815., 0.)),
    ] {
        let mut outputs = [Output::new(1, 800, 600), Output::new(2, 1200, 900)];
        outputs[1].position = position;
        outputs[1].scale = Scale::from_120(180);
        pack(&mut outputs);

        let (x, y) = canvas_to_logical(&outputs, start);
        let target = (x + step.0, y + step.1);
        assert_eq!(logical_to_canvas(&outputs, target), expected);
        outputs.reverse();
        assert_eq!(logical_to_canvas(&outputs, target), expected);
    }
}

fn desk(rects: &[(i32, i32, i32, i32)], scales: &[u32]) -> Vec<Output> {
    let mut outputs: Vec<_> = (1..)
        .zip(rects.iter().zip(scales.iter().cycle()))
        .map(|(id, (&(x, y, w, h), &scale))| {
            let scale = Scale::from_120(scale);
            let (w, h) = scale.size_to_physical((w, h));
            let mut output = Output::new(id, w, h);
            output.position = (x, y);
            output.scale = scale;
            output
        })
        .collect();
    pack(&mut outputs);
    outputs
}

#[test]
fn the_pointer_jumps_a_gap_at_its_height_and_slides_where_nothing_is_ahead() {
    let outputs = desk(&[(0, 0, 800, 600), (1000, 200, 800, 600)], &[120]);
    let on = |point| index_at(&outputs, point);
    let edge = (799., 300.);
    let there = pointer_moved_by(&outputs, edge, (5., 0.));
    assert_eq!((on(there), there), (1, (800., 100.)));
    let back = pointer_moved_by(&outputs, there, (-5., 0.));
    assert_eq!((on(back), back), (0, (799., 300.)));
    // Above the other one's top edge nothing is ahead: the pointer slides.
    let above = pointer_moved_by(&outputs, (799., 100.), (5., 7.));
    assert_eq!(above, (799., 107.));
}

#[test]
fn every_output_is_reached_from_every_other_wherever_they_stand() {
    let layouts: [&[(i32, i32, i32, i32)]; 6] = [
        &[(0, 0, 800, 600), (800, 0, 640, 360)],
        &[(0, 0, 800, 600), (3000, 100, 640, 360)],
        &[(0, 0, 800, 600), (2000, 2000, 640, 360)],
        &[
            (0, 0, 800, 600),
            (-900, -700, 640, 360),
            (2000, 900, 400, 400),
        ],
        &[
            (0, 0, 800, 600),
            (800, 550, 640, 360),
            (1440, 910, 640, 360),
        ],
        &[
            (500, 5000, 800, 600),
            (0, 0, 640, 360),
            (800, 500, 100, 100),
        ],
    ];

    for rects in layouts {
        let outputs = desk(rects, &[120, 180, 240]);

        for start in 0..outputs.len() {
            let mut seen = vec![start];
            let mut state = 0x2545_f491_4f6c_dd1d_u64;
            let canvas = outputs[start].canvas;
            let mut position = (f64::from(canvas.x + 5), f64::from(canvas.y + 5));
            let mut delta = (0., 0.);

            // A hand that moves in long strokes in changing directions.
            for step in 0..20_000 {
                if step % 60 == 0 {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    let part = |shift: u32| ((state >> shift) % 61) as f64 - 30.;
                    delta = (part(3), part(23));
                }

                position = pointer_moved_by(&outputs, position, delta);
                let index = index_at(&outputs, position);
                let canvas = outputs[index].canvas;
                assert!(position.0 >= f64::from(canvas.x) && position.1 >= 0.);
                assert!(position.0 < f64::from(canvas.x + canvas.w));
                assert!(position.1 < f64::from(canvas.h));

                if !seen.contains(&index) {
                    seen.push(index);
                }
            }

            assert_eq!(seen.len(), outputs.len(), "{rects:?} from {start}");
        }
    }
}

#[test]
fn quarter_steps_cross_the_same_edge_as_one_logical_unit() {
    for units in [120, 150, 180, 210] {
        let mut outputs = desk(&[(0, 0, 800, 600), (800, 0, 640, 360)], &[units, 180]);
        for vertical in [false, true] {
            if vertical {
                outputs[1].position = (0, 600);
            }

            let (origin, step) = if vertical {
                ((10., 599.), (0., 1.))
            } else {
                ((799., 10.), (1., 0.))
            };

            let from = outputs[0].to_canvas(origin);
            let across = pointer_moved_by(&outputs, from, step);
            assert_eq!(index_at(&outputs, across), 1);

            for (start, delta, expected) in
                [(from, step, across), (across, (-step.0, -step.1), from)]
            {
                let mut point = start;
                for _ in 0..4 {
                    point = pointer_moved_by(&outputs, point, (delta.0 / 4., delta.1 / 4.));
                }

                assert_eq!(point, expected, "scale {units}, vertical={vertical}");
            }
        }
    }
}

#[test]
fn fractional_rounding_keeps_the_last_logical_unit_reversible() {
    let mut outputs = [Output::new(1, 800, 600), Output::new(2, 640, 360)];
    outputs[0].scale = Scale::from_120(210);
    outputs[1].position = (outputs[0].logical_size().0, 0);
    pack(&mut outputs);
    let at = (f64::from(outputs[1].position.0) - 1., 10.);
    let mut position = outputs[0].to_canvas(at);
    for _ in 0..4 {
        position = pointer_moved_by(&outputs, position, (0.25, 0.));
    }

    assert_eq!(index_at(&outputs, position), 1);
    assert_eq!(position.0, 800.);
}

#[test]
fn moving_or_removing_a_bridge_updates_diagonal_access() {
    let mut outputs = desk(
        &[(0, 0, 800, 600), (1000, 800, 640, 360), (0, 800, 640, 360)],
        &[120],
    );
    let crosses = |outputs: &[Output]| {
        let point = pointer_moved_by(outputs, (799., 100.), (2., 0.));
        index_at(outputs, point) == 1
    };
    assert!(!crosses(&outputs));
    outputs[2].position = (0, 1500);
    assert!(crosses(&outputs));
    outputs[2].position = (0, 800);
    assert!(!crosses(&outputs));
    assert!(crosses(&outputs[..2]));
    outputs[2].canvas.w = 0;
    assert!(crosses(&outputs));
    assert_eq!(pointer_moved_by(&[], (12., 9.), (1., 1.)), (12., 9.));
}

#[test]
fn outward_pressure_and_invalid_extents_do_not_pull_the_pointer_back() {
    let mut outputs = desk(&[(0, 0, 800, 600), (1000, 200, 800, 600)], &[120]);
    let point = (799.75, 100.);
    assert_eq!(pointer_moved_by(&outputs, point, (0.5, 1.)), (799.75, 101.));
    outputs[0].canvas.w = 0;
    outputs[0].canvas.h = -1;
    assert_eq!(logical_bounds(&outputs), outputs[1].logical_rect());
    assert_eq!(logical_to_canvas(&outputs, (0., 0.)), (800., 0.));
    assert_eq!(pointer_moved_by(&outputs[..1], point, (0.5, 1.)), point);

    outputs[0] = Output::new(1, 800, 600);
    outputs[0].position.0 = i32::MIN;
    outputs[1].position.0 = i32::MAX;
    assert_eq!(logical_bounds(&outputs).w, i32::MAX);
    assert_eq!(logical_bounds(&[]), Rect::new(0, 0, 0, 0));
}
