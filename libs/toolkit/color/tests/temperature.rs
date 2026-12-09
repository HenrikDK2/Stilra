use stilra_color::{pq_decode, pq_encode};

#[test]
fn pq_clamps_black_white_and_out_of_range_values() {
    const PEAK_NITS: f32 = 10_000.;
    assert_eq!(pq_encode(f32::NEG_INFINITY), 0.);
    assert_eq!(pq_encode(0.), 0.);
    assert_eq!(pq_encode(PEAK_NITS), 1.);
    assert_eq!(pq_encode(f32::INFINITY), 1.);
    assert_eq!(pq_decode(f32::NEG_INFINITY), 0.);
    assert_eq!(pq_decode(0.), 0.);
    assert_eq!(pq_decode(1.), PEAK_NITS);
    assert_eq!(pq_decode(f32::INFINITY), PEAK_NITS);
}
