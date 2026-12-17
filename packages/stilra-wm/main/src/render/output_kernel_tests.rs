//! The default SDR frame on an HDR output: colorimetric sRGB decoded with gamma 2.2.
use super::sdr_transform;
use stilra_color::{Options, pq_encode};

const WHITE: u16 = 200;

fn close(got: f32, nits: f32) {
    let want = pq_encode(nits);

    assert!(
        (got - want).abs() < 1e-3,
        "{got} vs PQ({nits} nits) = {want}"
    );
}

#[stilra_unit::test]
fn srgb_red_lands_on_the_bt2020_red_column_at_the_sdr_white() {
    let red = sdr_transform(WHITE, Options::default()).pixel([1., 0., 0.]);

    // sRGB to BT.2020 (D65): red column 0.6274, 0.0691, 0.0164, scaled to 200 nits.
    close(red[0], 125.48);
    close(red[1], 13.82);
    close(red[2], 3.28);
    assert_eq!(
        (red[0] * 1023.).round() as u32,
        (pq_encode(125.48) * 1023.).round() as u32,
        "10-bit red code"
    );
}

#[stilra_unit::test]
fn grays_decode_with_gamma_22_not_the_piecewise_curve() {
    let transform = sdr_transform(WHITE, Options::default());

    for signal in [0.05f32, 0.18, 0.5, 0.8, 1.] {
        let gray = transform.pixel([signal; 3]);
        let nits = f32::from(WHITE) * signal.powf(2.2);

        for channel in gray {
            close(channel, nits);
        }
    }
}
