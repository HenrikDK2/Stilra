//! The monitors of one card: what is connected, and a plan for each one that can light up.
use super::{
    connector_name,
    modeset::{modeset_props, print_dry_run},
};
use crate::{
    heads::routes::{self, Kind, NoRoute, Route, Topology},
    plan::{FORMAT, Options, Plan, Result, hdr, hz, select, vrr},
};
use std::{cell::RefCell, collections::HashMap, io, path::Path};
use stilra_sys_display::drm::{self, Card, Connector, Mode, Resources};

/// The format of cursor sprites.
const CURSOR_FORMAT: u32 = u32::from_le_bytes(*b"AR24");

/// Which monitors to plan.
pub struct Wanted<'a> {
    /// Hardware of the monitors that already run. Their connectors are left out.
    pub held: &'a [Route],
    /// Most monitors to plan; discovery reads no connector after them.
    pub limit: usize,
}

/// The monitors discovery found on a card.
#[derive(Default)]
pub struct Found {
    pub lit: Vec<Plan>,
    pub dark: Vec<Dark>,
}

/// A connected monitor that shows nothing, and why.
pub struct Dark {
    pub name: String,
    pub reason: String,
}

/// A connected monitor before its hardware is chosen.
struct Monitor {
    connector: Connector,
    name: String,
    caps: Option<stilra_display::Capabilities>,
    mode: Mode,
}

/// What discovery has chosen for one connector.
pub(super) struct Choice<'a> {
    pub opts: &'a Options,
    pub card: &'a Card,
    pub connector: &'a Connector,
    pub name: &'a str,
    pub crtc: u32,
    pub pipe: u32,
    pub mode: &'a Mode,
}

/// The planes a connector's CRTC drives: the primary plane with its color plan, and an
/// optional cursor plane.
pub(super) struct Planes<'a> {
    pub primary: &'a drm::Plane,
    pub color: hdr::ConnectorPlan,
    pub cursor: Option<&'a drm::Plane>,
}

/// Plans every wanted monitor of the card. With one monitor its failure is the result;
/// beside others it only stays dark.
pub(super) fn find(
    opts: &Options,
    (card, node): (&Card, &Path),
    wanted: &Wanted<'_>,
) -> Result<Found> {
    let resources = card.resources()?;
    let mut found = Found::default();
    let mut first_error = None;
    let mut refuse = |found: &mut Found, name: String, error: Box<dyn std::error::Error>| {
        found.dark.push(Dark {
            name,
            reason: error.to_string(),
        });
        first_error.get_or_insert(error);
    };
    let mut monitors = Vec::new();

    for connector in connected(opts, (card, &resources), wanted)? {
        let name = connector_name(&connector);

        match monitor(opts, connector, name.clone()) {
            Ok(monitor) => monitors.push(monitor),
            Err(error) => refuse(&mut found, name, error),
        }
    }

    if !monitors.is_empty() {
        let planes = card
            .plane_ids()?
            .into_iter()
            .map(|id| card.plane(id))
            .collect::<io::Result<Vec<_>>>()?;
        let routed = route(opts, (card, &resources), (&monitors, &planes), wanted.held)?;

        for (monitor, routed) in monitors.iter().zip(routed) {
            let plan = routed.map_err(Into::into).and_then(|(route, color)| {
                plan(opts, (card, node), monitor, (route, color, &planes))
            });

            match plan {
                Ok(plan) => found.lit.push(plan),
                Err(error) => refuse(&mut found, monitor.name.clone(), error),
            }
        }
    }

    match first_error {
        Some(error) if found.lit.is_empty() => Err(error),
        _ => Ok(found),
    }
}

/// The connectors with a monitor that may light up.
fn connected(
    opts: &Options,
    (card, resources): (&Card, &Resources),
    wanted: &Wanted<'_>,
) -> io::Result<Vec<Connector>> {
    let mut connectors = Vec::new();

    for &id in &resources.connectors {
        if connectors.len() == wanted.limit {
            break;
        }

        if wanted.held.iter().any(|route| route.connector == id) {
            continue;
        }

        let connector = match card.connector(id) {
            // A dock can take its connectors away while they are read.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            connector => connector?,
        };
        let usable = connector.connection == 1 && (opts.dry || !connector.modes.is_empty());
        let chosen = |name: &String| *name == connector_name(&connector);

        if usable && opts.output.as_ref().is_none_or(chosen) {
            connectors.push(connector);
        }
    }

    Ok(connectors)
}

fn monitor(opts: &Options, connector: Connector, name: String) -> Result<Monitor> {
    // EDID is best-effort: a hostile or quirky sink must not abort discovery.
    let caps = connector.edid.as_deref().and_then(|bytes| {
        stilra_display::parse(bytes)
            .inspect_err(|error| {
                stilra_log::warn!("kms", "{name}: ignoring unparsable EDID: {error}")
            })
            .ok()
    });
    let mode = select(&connector.modes, caps.as_ref(), opts.mode.as_deref())?;

    if !(5..=8192).contains(&mode.hdisplay) || !(5..=8192).contains(&mode.vdisplay) {
        return Err("mode exceeds compositor output size range".into());
    }

    Ok(Monitor {
        connector,
        name,
        caps,
        mode,
    })
}

type Routed = std::result::Result<(Route, hdr::ConnectorPlan), NoRoute>;

/// The hardware of each monitor, with the color plan its primary plane allows.
fn route(
    opts: &Options,
    (card, resources): (&Card, &Resources),
    (monitors, planes): (&[Monitor], &[drm::Plane]),
    held: &[Route],
) -> Result<Vec<Routed>> {
    let topology = Topology {
        crtcs: resources
            .crtcs
            .iter()
            .map(|&id| {
                Ok(routes::Crtc {
                    id,
                    active: card.crtc(id)?.mode_valid != 0,
                })
            })
            .collect::<io::Result<_>>()?,
        connectors: monitors
            .iter()
            .map(|monitor| wiring(card, &monitor.connector))
            .collect::<io::Result<_>>()?,
        planes: planes.iter().filter_map(plane).collect(),
    };
    // The color plan of a plane decides whether it is the best one, and is kept for the
    // plane that wins.
    let colors = RefCell::new(HashMap::new());
    let suits = |connector: &routes::Connector, plane: &routes::Plane| {
        let monitor = monitors
            .iter()
            .find(|monitor| monitor.connector.id == connector.id)?;
        let formats = &planes.iter().find(|known| known.id == plane.id)?.formats;
        let color = color(opts, monitor, formats);
        let rank = if color.hdr.is_some() {
            Some(1)
        } else {
            formats.contains(&FORMAT).then_some(0)
        };
        colors.borrow_mut().insert((connector.id, plane.id), color);

        rank
    };
    let routes = routes::routes(&topology, held, suits);
    let mut colors = colors.into_inner();

    Ok(routes
        .into_iter()
        .map(|route| {
            let route = route?;
            let color = colors
                .remove(&(route.connector, route.primary))
                .ok_or(NoRoute::Primary)?;

            Ok((route, color))
        })
        .collect())
}

/// The CRTCs a connector is and could be wired to. An encoder that serves several
/// connectors can show the CRTC of another one, so only the connector's own says which
/// CRTC drives it.
fn wiring(card: &Card, connector: &Connector) -> io::Result<routes::Connector> {
    let current = connector
        .properties
        .get("CRTC_ID")
        .and_then(|property| u32::try_from(property.value).ok());
    let encoders = std::iter::once(connector.encoder)
        .chain(connector.encoders.iter().copied())
        .filter(|id| *id != 0)
        .map(|id| Ok(card.encoder(id)?.possible_crtcs))
        .collect::<io::Result<_>>()?;

    Ok(routes::Connector {
        id: connector.id,
        crtc: current.unwrap_or(0),
        encoders,
    })
}

/// A plane as the choice of routes sees it; `None` for one no monitor can use.
fn plane(plane: &drm::Plane) -> Option<routes::Plane> {
    let kind = match plane.properties.get("type")?.value {
        0 => Kind::Overlay,
        1 => Kind::Primary,
        2 if plane.formats.contains(&CURSOR_FORMAT) => Kind::Cursor,
        _ => return None,
    };

    Some(routes::Plane {
        id: plane.id,
        kind,
        possible_crtcs: plane.possible_crtcs,
        crtc: plane.crtc,
    })
}

fn color(opts: &Options, monitor: &Monitor, formats: &[u32]) -> hdr::ConnectorPlan {
    let mut caps = monitor.caps.clone();
    let mut color = hdr::ConnectorPlan::new(
        opts.hdr_request(&monitor.name),
        caps.as_mut(),
        &monitor.connector.properties,
        formats,
        &opts.overrides,
        opts.tuning.brightness,
    );

    if let Some(hdr) = color.hdr.as_mut() {
        crate::plan::plan_white(hdr, &monitor.name);
    }

    color
}

fn plan(
    opts: &Options,
    (card, node): (&Card, &Path),
    monitor: &Monitor,
    (route, color, planes): (Route, hdr::ConnectorPlan, &[drm::Plane]),
) -> Result<Plan> {
    let Monitor {
        connector,
        name,
        caps,
        mode,
    } = monitor;
    let choice = Choice {
        opts,
        card,
        connector,
        name,
        crtc: route.crtc,
        pipe: route.pipe,
        mode,
    };
    let known = |id: u32| planes.iter().find(|plane| plane.id == id);
    let planes = Planes {
        primary: known(route.primary).ok_or(NoRoute::Primary)?,
        color,
        cursor: route.cursor.and_then(known),
    };
    let previous_metadata = card.property_blob(&connector.properties, drm::HDR_OUTPUT_METADATA)?;
    let crtc_properties = card.properties(route.crtc, drm::CRTC)?;
    let vrr = vrr::Plan::new(opts, name, &connector.properties, &crtc_properties);

    // Only `--dry-run` reports on stdout; a live re-plan (`stilra hdr`) is silent.
    if opts.dry {
        crate::plan::report::print_mode(node, name, mode, &vrr, caps.as_ref());
    }

    let props = modeset_props(&choice, &crtc_properties, &vrr, &planes)?;

    if opts.dry {
        print_dry_run(&choice, &crtc_properties, &planes, &props)?;
    } else {
        planes.color.log(name);
    }

    stilra_log::info!(
        "kms",
        device = node,
        output = name,
        size = (mode.hdisplay, mode.vdisplay),
        refresh_hz = hz(mode),
        crtc = route.crtc,
        cursor_plane = route.cursor,
        "DRM mode selected"
    );

    Ok(Plan {
        card: card.clone(),
        pipe: route.pipe,
        connector: connector.id,
        name: name.clone(),
        color: planes.color,
        previous_metadata,
        crtc: route.crtc,
        plane: route.primary,
        cursor: route.cursor,
        mode: *mode,
        vrr,
        props,
    })
}
