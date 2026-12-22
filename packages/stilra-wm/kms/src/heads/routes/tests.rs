//! The plane and encoder masks follow what each driver's source creates; none was saved
//! from a device.
use super::*;

const FREE: u32 = 0;

fn crtcs(count: u32, active: &[u32]) -> Vec<Crtc> {
    (0..count)
        .map(|pipe| Crtc {
            id: 40 + pipe,
            active: active.contains(&(40 + pipe)),
        })
        .collect()
}

fn connector(id: u32, crtc: u32, possible: u32) -> Connector {
    Connector {
        id,
        crtc,
        encoders: vec![possible],
    }
}

fn plane(id: u32, kind: Kind, possible_crtcs: u32) -> Plane {
    Plane {
        id,
        kind,
        possible_crtcs,
        crtc: FREE,
    }
}

/// Every pipe has its own primary, two overlay and cursor planes, and every encoder
/// reaches every pipe.
fn intel(connectors: Vec<Connector>, active: &[u32]) -> Topology {
    let planes = (0..4)
        .flat_map(|pipe| {
            [
                plane(100 + 10 * pipe, Kind::Primary, 1 << pipe),
                plane(101 + 10 * pipe, Kind::Overlay, 1 << pipe),
                plane(102 + 10 * pipe, Kind::Overlay, 1 << pipe),
                plane(103 + 10 * pipe, Kind::Cursor, 1 << pipe),
            ]
        })
        .collect();

    Topology {
        crtcs: crtcs(4, active),
        connectors,
        planes,
    }
}

/// Primary and cursor planes per CRTC; the overlay planes fit all of them.
fn amd(connectors: Vec<Connector>) -> Topology {
    let mut planes: Vec<Plane> = (0..4)
        .flat_map(|pipe| {
            [
                plane(100 + pipe, Kind::Primary, 1 << pipe),
                plane(110 + pipe, Kind::Cursor, 1 << pipe),
            ]
        })
        .collect();
    planes.extend((0..3).map(|index| plane(120 + index, Kind::Overlay, 0xf)));

    Topology {
        crtcs: crtcs(4, &[]),
        connectors,
        planes,
    }
}

fn any(_: &Connector, _: &Plane) -> Option<u8> {
    Some(0)
}

fn routed(topology: &Topology, held: &[Route]) -> Vec<Route> {
    routes(topology, held, any)
        .into_iter()
        .map(Result::unwrap)
        .collect()
}

fn crtc_of(routes: &[Result<Route, NoRoute>]) -> Vec<Option<u32>> {
    routes
        .iter()
        .map(|route| route.as_ref().ok().map(|route| route.crtc))
        .collect()
}

#[test]
fn a_single_monitor_keeps_its_crtc_and_gets_every_overlay() {
    let mut topology = intel(vec![connector(70, 42, 0xf)], &[42]);
    topology.planes[8].crtc = 42;

    assert_eq!(
        routed(&topology, &[]),
        [Route {
            connector: 70,
            crtc: 42,
            pipe: 2,
            primary: 120,
            cursor: Some(123),
            overlays: vec![121, 122],
        }]
    );
}

#[test]
fn a_dark_monitor_takes_the_first_idle_crtc() {
    let topology = intel(vec![connector(70, FREE, 0xe)], &[41]);
    assert_eq!(routed(&topology, &[])[0].crtc, 42);
}

#[test]
fn two_monitors_never_share_hardware() {
    // The console mirrors itself on both connectors with one CRTC.
    let topology = intel(vec![connector(70, 40, 0xf), connector(71, 40, 0xf)], &[40]);
    let routes = routed(&topology, &[]);

    assert_eq!((routes[0].crtc, routes[1].crtc), (40, 41));
    assert_eq!((routes[0].primary, routes[1].primary), (100, 110));
    assert_eq!((routes[0].cursor, routes[1].cursor), (Some(103), Some(113)));
}

#[test]
fn a_flexible_connector_makes_way_for_a_constrained_one() {
    let topology = intel(vec![connector(70, FREE, 0xf), connector(71, FREE, 1)], &[]);
    let routes = routed(&topology, &[]);

    assert_eq!((routes[0].crtc, routes[1].crtc), (41, 40));
}

#[test]
fn an_earlier_monitor_never_loses_its_picture_to_a_later_one() {
    let topology = intel(vec![connector(70, FREE, 1), connector(71, FREE, 1)], &[]);
    let routes = routes(&topology, &[], any);

    assert_eq!(crtc_of(&routes), [Some(40), None]);
    assert_eq!(routes[1], Err(NoRoute::Crtc));
}

#[test]
fn a_fifth_monitor_on_four_crtcs_stays_dark() {
    let connectors = (0..5).map(|index| connector(70 + index, FREE, 0xf));
    let routes = routes(&intel(connectors.collect(), &[]), &[], any);

    assert_eq!(routes.iter().filter(|route| route.is_ok()).count(), 4);
    assert_eq!(routes[4], Err(NoRoute::Crtc));
}

#[test]
fn a_running_monitor_keeps_its_route_when_another_arrives() {
    let running = routed(&amd(vec![connector(70, FREE, 0xf)]), &[]);
    assert_eq!(running[0].overlays, [120, 121, 122]);

    // The newcomer can only use the CRTC that is taken.
    let constrained = amd(vec![connector(71, FREE, 1)]);
    assert_eq!(
        routes(&constrained, &running, any),
        [Err(NoRoute::Crtc)],
        "a monitor that works never moves"
    );

    let mut topology = amd(vec![connector(71, FREE, 0xf)]);
    topology.crtcs[0].active = true;
    let added = routed(&topology, &running);
    assert_eq!((added[0].crtc, added[0].primary), (41, 101));
    assert!(added[0].overlays.is_empty());
}

#[test]
fn shared_overlays_are_dealt_out_evenly() {
    let topology = amd(vec![connector(70, FREE, 0xf), connector(71, FREE, 0xf)]);
    let routes = routed(&topology, &[]);

    assert_eq!(routes[0].overlays, [120, 122]);
    assert_eq!(routes[1].overlays, [121]);
}

#[test]
fn a_plane_that_shows_on_another_crtc_is_left_alone() {
    let mut topology = Topology {
        crtcs: crtcs(2, &[41]),
        connectors: vec![connector(70, FREE, 1)],
        planes: vec![
            plane(100, Kind::Primary, 3),
            plane(101, Kind::Primary, 3),
            plane(102, Kind::Cursor, 3),
        ],
    };
    topology.planes[1].crtc = 41;
    topology.planes[2].crtc = 41;
    let route = &routed(&topology, &[])[0];
    assert_eq!((route.primary, route.cursor), (100, None));

    topology.planes[0].crtc = 41;
    assert_eq!(routes(&topology, &[], any), [Err(NoRoute::Primary)]);
}

#[test]
fn the_best_primary_plane_wins_and_the_last_of_equal_ones() {
    let topology = Topology {
        crtcs: crtcs(1, &[]),
        connectors: vec![connector(70, FREE, 1)],
        planes: (100..104).map(|id| plane(id, Kind::Primary, 1)).collect(),
    };
    let rank = |ranks: [Option<u8>; 4]| {
        routes(&topology, &[], move |_, plane| {
            ranks[plane.id as usize - 100]
        })
        .remove(0)
        .map(|route| route.primary)
    };

    assert_eq!(rank([Some(1), Some(1), Some(1), None]), Ok(102));
    assert_eq!(rank([Some(2), Some(2), Some(1), Some(1)]), Ok(101));
    assert_eq!(rank([None; 4]), Err(NoRoute::Primary));
}

#[test]
fn a_card_without_hardware_refuses_without_a_panic() {
    let topology = Topology {
        connectors: vec![connector(70, 40, u32::MAX)],
        ..Topology::default()
    };
    assert_eq!(routes(&topology, &[], any), [Err(NoRoute::Crtc)]);
}
