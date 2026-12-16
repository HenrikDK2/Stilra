//! Per-client caps on objects a client can pile up without ever being answered.

use super::*;
use stilra_test::Watchdog;

fn survives(flood: impl FnOnce(&Globals, &EventQueue<St>, &Connection)) -> Result<(), String> {
    let _w = Watchdog::start("limits", Duration::from_secs(120));
    let mut comp = Compositor::start("limits");
    let conn = comp.connect();
    let (globals, mut queue) = registry_queue_init::<St>(&conn).unwrap();
    let mut state = St::default();
    flood(&globals, &queue, &conn);
    let result = queue
        .roundtrip(&mut state)
        .map(|_| ())
        .map_err(|e| e.to_string());
    comp.assert_alive();
    result
}

type Globals = GlobalList;

#[test]
fn a_reasonable_number_of_data_devices_is_allowed() {
    survives(|globals, queue, _| {
        let q = queue.handle();
        let seat: WlSeat = globals.bind(&q, 1..=5, ()).unwrap();
        let manager: WlDataDeviceManager = globals.bind(&q, 1..=3, ()).unwrap();
        let devices: Vec<_> = (0..4)
            .map(|_| manager.get_data_device(&seat, &q, ()))
            .collect();
        std::mem::forget(devices);
    })
    .expect("a few devices");
}

#[test]
fn a_flood_of_data_devices_is_a_protocol_error() {
    let result = survives(|globals, queue, conn| {
        let q = queue.handle();
        let seat: WlSeat = globals.bind(&q, 1..=5, ()).unwrap();
        let manager: WlDataDeviceManager = globals.bind(&q, 1..=3, ()).unwrap();

        for _ in 0..200 {
            std::mem::forget(manager.get_data_device(&seat, &q, ()));
        }

        flush(conn);
    });
    assert!(result.is_err(), "200 data devices were accepted");
}

#[test]
fn a_flood_of_frame_callbacks_is_a_protocol_error() {
    let result = survives(|globals, queue, conn| {
        let q = queue.handle();
        let compositor: WlCompositor = globals.bind(&q, 1..=4, ()).unwrap();
        let surface = compositor.create_surface(&q, ());

        for i in 0..10_000 {
            surface.frame(&q, ());

            if i % 200 == 0 {
                let _ = conn.flush();
            }
        }

        let _ = conn.flush();
    });
    assert!(
        result.is_err(),
        "10000 pending frame callbacks were accepted"
    );
}

#[test]
fn ordinary_frame_callbacks_are_allowed() {
    survives(|globals, queue, _| {
        let q = queue.handle();
        let compositor: WlCompositor = globals.bind(&q, 1..=4, ()).unwrap();
        let surface = compositor.create_surface(&q, ());

        for _ in 0..8 {
            surface.frame(&q, ());
            surface.commit();
        }
    })
    .expect("a few callbacks");
}
