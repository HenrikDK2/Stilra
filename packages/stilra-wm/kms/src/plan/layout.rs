//! Read-only connector, mode, CRTC and canvas planning.

use super::{Options, Result};
use std::path::Path;
use wm_output::{outputs::Output, scale::Scale};

struct Head {
    output: Output,
    crtcs: u32,
    crtc: usize,
}

pub fn print(path: &Path, options: &Options) -> Result<()> {
    let source = std::fs::read_to_string(path)?;
    let mut heads = Vec::new();

    for row in source.lines() {
        if row.trim().is_empty() {
            continue;
        }

        if let Some(head) = read_head(row, options)? {
            heads.push(head);
        }
    }

    if heads.is_empty() {
        return Err("no matching connected output".into());
    }

    let mut owners = [None; 32];

    for index in 0..heads.len() {
        if !assign(index, &heads, &mut owners, &mut 0) {
            return Err(format!("no available CRTC for {}", heads[index].output.name).into());
        }
    }

    for (slot, owner) in owners.into_iter().enumerate() {
        if let Some(index) = owner {
            heads[index].crtc = slot;
        }
    }

    let mut outputs: Vec<_> = heads.iter_mut().map(|head| &mut head.output).collect();
    let mut right = 0;

    for output in &mut outputs {
        output.position = output.configured_position.unwrap_or((right, 0));
        right = right.max(output.position.0 + output.logical_size().0);
    }

    // perf-ok: stable order matters (outputs at equal positions keep config order)
    outputs.sort_by_key(|output| output.position);
    let mut x = 0;

    for output in outputs {
        output.canvas.x = x;
        x += output.canvas.w;
    }

    for head in heads {
        let output = head.output;
        let (width, height) = output.native_size();
        println!(
            "{} {}x{}@{:.3} crtc-index={} canvas {},0 logical {},{}",
            output.name,
            width,
            height,
            f64::from(output.refresh_mhz) / 1000.,
            head.crtc,
            output.canvas.x,
            output.position.0,
            output.position.1,
        );
        super::rotation::print(&output.name, output.transform, None);
    }

    Ok(())
}

fn read_head(row: &str, options: &Options) -> Result<Option<Head>> {
    let mut fields = row.split_whitespace();
    let name = fields.next().ok_or("missing connector name")?;
    let crtcs = u32::from_str_radix(fields.next().ok_or("missing CRTC mask")?, 16)?;
    let config = options.named.iter().find(|output| output.name == name);

    if options
        .output
        .as_deref()
        .is_some_and(|output| output != name)
        || config.is_some_and(|output| output.enabled == Some(false))
    {
        return Ok(None);
    }

    let requested = options
        .mode
        .as_deref()
        .map(parse_mode)
        .transpose()?
        .or(config.and_then(|output| output.mode));
    let mode = fields
        .map(parse_mode)
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .filter(|candidate| {
            requested.is_none_or(|mode| {
                candidate.width == mode.width
                    && candidate.height == mode.height
                    && mode.refresh_mhz.is_none_or(|refresh| {
                        candidate
                            .refresh_mhz
                            .is_some_and(|rate| rate.abs_diff(refresh) < 510)
                    })
            })
        })
        .min_by_key(|candidate| {
            requested
                .and_then(|mode| mode.refresh_mhz)
                .zip(candidate.refresh_mhz)
                .map_or(0, |(expected, actual)| expected.abs_diff(actual))
        })
        .ok_or_else(|| format!("{name}: requested mode unavailable"))?;
    let mut output = Output::new(0, mode.width, mode.height);
    output.name = name.to_owned();
    output.set_transform(super::rotation::configured(options, name));
    output.refresh_mhz = mode.refresh_mhz.ok_or("snapshot mode needs refresh rate")?;
    output.configured_position = config.and_then(|output| output.position);
    output.scale = Scale::from_120(
        config
            .and_then(|output| output.scale_120)
            .unwrap_or(options.scale_120),
    );

    Ok(Some(Head {
        output,
        crtcs,
        crtc: 0,
    }))
}

fn parse_mode(spec: &str) -> Result<wm_settings::config::Mode> {
    let (size, refresh) = spec.split_once('@').ok_or("expected WxH@Hz")?;
    let (width, height) = size.split_once('x').ok_or("expected WxH@Hz")?;
    let (width, height) = (width.parse()?, height.parse()?);
    let refresh = refresh.parse::<f64>()?;

    if !(5..=8192).contains(&width)
        || !(5..=8192).contains(&height)
        || !(1.0..=1000.0).contains(&refresh)
    {
        return Err("invalid snapshot mode".into());
    }

    Ok(wm_settings::config::Mode {
        width,
        height,
        refresh_mhz: Some((refresh * 1000.).round() as i32),
    })
}

/// Find an augmenting path so a flexible connector can yield to a constrained one.
fn assign(index: usize, heads: &[Head], owners: &mut [Option<usize>], visited: &mut u32) -> bool {
    let candidates = heads[index].crtcs;

    for slot in 0..owners.len().min(32) {
        let bit = 1 << slot;

        if candidates & bit == 0 || *visited & bit != 0 {
            continue;
        }

        *visited |= bit;

        if owners[slot].is_none_or(|owner| assign(owner, heads, owners, visited)) {
            owners[slot] = Some(index);
            return true;
        }
    }

    false
}
