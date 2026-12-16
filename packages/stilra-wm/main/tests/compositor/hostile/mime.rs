//! One client's selection offers unbounded MIME types; the client focused next must still
//! connect and see a bounded list.

use super::*;
use stilra_test::Watchdog;

const CAP: usize = 128;

#[test]
fn mime_flood_does_not_disconnect_the_next_focused_client() {
    let _w = Watchdog::start("mime_flood", Duration::from_secs(240));
    let mut comp = Compositor::start("mime-flood");

    // The attacker's focused window owns a selection with far too many long types.
    let ca = comp.connect();
    let (ga, mut qa) = registry_queue_init::<St>(&ca).unwrap();
    let mut sa = St::default();
    let _wa = map(&ga, &mut qa, &mut sa);
    let h = qa.handle();
    let seat: WlSeat = ga.bind(&h, 1..=5, ()).unwrap();
    let ddm: WlDataDeviceManager = ga.bind(&h, 1..=3, ()).unwrap();
    let dev = ddm.get_data_device(&seat, &h, ());
    let src = ddm.create_data_source(&h, ());
    let long = "x".repeat(200);

    for i in 0..20_000 {
        src.offer(format!("{long}/{i}"));

        if i % 20 == 0 {
            flush(&ca);
        }
    }

    dev.set_selection(Some(&src), 0);
    // `roundtrip` flushes once and fails on a full socket; drain the flood first.
    flush(&ca);
    qa.roundtrip(&mut sa).unwrap();
    comp.assert_alive();

    // The victim maps a window, takes focus and asks for its data device.
    let cb = comp.connect();
    let (gb, mut qb) = registry_queue_init::<St>(&cb).unwrap();
    let mut sb = St::default();
    let _wb = map(&gb, &mut qb, &mut sb);
    let hb = qb.handle();
    let seat_b: WlSeat = gb.bind(&hb, 1..=5, ()).unwrap();
    let ddm_b: WlDataDeviceManager = gb.bind(&hb, 1..=3, ()).unwrap();
    let _dev_b = ddm_b.get_data_device(&seat_b, &hb, ());
    let result = qb.roundtrip(&mut sb);
    comp.assert_alive();
    assert!(
        result.is_ok(),
        "the victim was disconnected by the MIME flood"
    );
    assert!(sb.offers <= CAP, "the victim saw {} types", sb.offers);
}
