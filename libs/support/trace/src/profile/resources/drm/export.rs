//! Export observed aggregate values with explicit identity and collection limits.
use super::{
    CATEGORIES, CLIENTS, ENGINES, FDINFO_BYTES, FDS, REASONS, REGIONS, Region, SCANNED_FDS, Sample,
    TRUNCATED,
};
use crate::profile::json_string;
use std::io::{self, Write};

fn comma(out: &mut impl Write, first: &mut bool) -> io::Result<()> {
    if !*first {
        out.write_all(b",")?;
    }

    *first = false;
    Ok(())
}

fn entry(out: &mut impl Write, first: &mut bool, key: &str, value: u64) -> io::Result<()> {
    comma(out, first)?;
    json_string(out, key)?;
    write!(out, ":{value}")
}

fn maps(out: &mut impl Write, sample: &Sample) -> io::Result<()> {
    out.write_all(br#""gpu_engine_ns":{"#)?;
    let mut first = true;

    for engine in &sample.engines {
        if !engine.name.is_empty() && !engine.invalid {
            let tag = engine.name.tag();
            let name = String::from_utf8_lossy(tag.as_bytes());
            entry(
                out,
                &mut first,
                &format!("rolling/aggregate/drm-engine-{name}"),
                engine.value,
            )?;
        }
    }

    out.write_all(br#"},"gpu_memory_bytes":{"#)?;
    first = true;

    for region in &sample.regions {
        let tag = region.name.tag();
        let name = String::from_utf8_lossy(tag.as_bytes());

        for (index, category) in CATEGORIES.iter().enumerate() {
            if region.present & !region.invalid & (1 << index) != 0 {
                entry(
                    out,
                    &mut first,
                    &format!("rolling/aggregate/drm-{category}-{name}"),
                    region.values[index],
                )?;
            }
        }
    }

    out.write_all(b"}")
}

fn memory(out: &mut impl Write, sample: &Sample) -> io::Result<()> {
    out.write_all(b"[")?;
    let mut first = true;

    for region in sample
        .regions
        .iter()
        .filter(|region| !region.name.is_empty())
    {
        for (index, category) in CATEGORIES.iter().enumerate() {
            comma(out, &mut first)?;
            out.write_all(br#"{"region":"#)?;
            let tag = region.name.tag();
            json_string(out, &String::from_utf8_lossy(tag.as_bytes()))?;
            write!(out, r#","category":"{category}","bytes":"#)?;
            let (available, reason) = reason(sample, region, index);

            if available {
                write!(out, "{}", region.values[index])?;
            } else {
                out.write_all(b"null")?;
            }

            let status = if available { "partial" } else { "unavailable" };
            write!(out, r#","status":"{status}","reason":"{reason}"}}"#)?;
        }
    }

    out.write_all(b"]")
}

fn reason(sample: &Sample, region: &Region, index: usize) -> (bool, &'static str) {
    let mask = 1 << index;

    if region.present & mask == 0 {
        (false, "not_reported")
    } else if region.invalid & mask != 0 {
        (false, "invalid_or_overflowed_counter")
    } else if region.partial & mask != 0 {
        (true, "missing_client_counters")
    } else if sample.flags != 0 {
        (true, "incomplete_fdinfo")
    } else {
        (true, "process_region_aggregation")
    }
}

fn reasons(out: &mut impl Write, sample: &Sample) -> io::Result<()> {
    out.write_all(br#"["process_region_aggregation""#)?;

    let unavailable = if sample.observed_ns == 0 {
        Some("not_sampled")
    } else if sample.fds == 0 {
        Some("no_observed_drm_descriptors")
    } else if sample.clients == 0 {
        Some("no_identified_drm_clients")
    } else if !sample
        .regions
        .iter()
        .any(|region| region.present & !region.invalid != 0)
    {
        Some("memory_counters_unavailable")
    } else {
        None
    };

    for reason in unavailable.into_iter().chain(
        REASONS
            .iter()
            .filter_map(|(name, flag)| (sample.flags & flag != 0).then_some(*name)),
    ) {
        out.write_all(b",")?;
        json_string(out, reason)?;
    }

    out.write_all(b"]")
}

fn timestamp(out: &mut impl Write, value: u64) -> io::Result<()> {
    if value == 0 {
        out.write_all(b"null")
    } else {
        write!(out, "{value}")
    }
}

pub(super) fn write(out: &mut impl Write, sample: &Sample) -> io::Result<()> {
    maps(out, sample)?;
    let available = sample
        .regions
        .iter()
        .any(|region| region.present & !region.invalid != 0)
        || sample
            .engines
            .iter()
            .any(|engine| !engine.name.is_empty() && !engine.invalid);
    let status = if available { "partial" } else { "unavailable" };
    write!(
        out,
        r#","gpu_fdinfo":{{"status":"{status}","scope":"process_region_aggregate","clients":null,"client_count":{},"descriptor_count":{},"unique_physical_bytes":false,"truncated":{},"observed_ns":"#,
        sample.clients,
        sample.fds,
        sample.flags & TRUNCATED != 0
    )?;
    timestamp(out, sample.observed_ns)?;
    out.write_all(br#","fd_inventory_ns":"#)?;
    timestamp(out, sample.inventory_ns)?;
    write!(
        out,
        r#","limits":{{"fds":{FDS},"clients":{CLIENTS},"regions":{REGIONS},"engines":{ENGINES},"name_bytes":24,"fdinfo_bytes":{FDINFO_BYTES},"scanned_fds":{SCANNED_FDS}}},"reasons":"#
    )?;
    reasons(out, sample)?;
    out.write_all(br#","memory":"#)?;
    memory(out, sample)?;
    out.write_all(b"}")
}
