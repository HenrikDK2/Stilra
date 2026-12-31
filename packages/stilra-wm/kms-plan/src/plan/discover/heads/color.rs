use super::{Monitor, Options, hdr};

pub(super) fn plan(opts: &Options, monitor: &Monitor, formats: &[u32]) -> hdr::ConnectorPlan {
    let mut caps = monitor.caps.clone();
    let description = caps
        .as_ref()
        .map(stilra_display::Capabilities::description)
        .unwrap_or_default();
    let mut color = hdr::ConnectorPlan::new(
        opts.hdr_request_for(&monitor.name, &description),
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
