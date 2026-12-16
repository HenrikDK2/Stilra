use super::{GpuSample, Path, fs, percent, read};

pub(super) fn model(device: &Path, pci: &str) -> Option<String> {
    let (_, chip) = pci.split_once(':')?;
    let revision = read(device, "revision")?;
    let revision = revision.trim_start_matches("0x");
    ["/run/opengl-driver", "/run/current-system/sw", "/usr"]
        .into_iter()
        .find_map(|root| {
            let ids = fs::read_to_string(format!("{root}/share/libdrm/amdgpu.ids")).ok()?;
            lookup(&ids, chip, revision)
        })
}

fn lookup(ids: &str, chip: &str, revision: &str) -> Option<String> {
    ids.lines().find_map(|line| {
        let mut fields = line.splitn(3, ',').map(str::trim);
        if fields.next()?.eq_ignore_ascii_case(chip)
            && fields.next()?.eq_ignore_ascii_case(revision)
        {
            Some(fields.next()?.to_owned())
        } else {
            None
        }
    })
}

pub(super) fn clock(device: &Path, file: &str) -> Option<f64> {
    read(device, file)?.lines().find_map(|line| {
        let selected = line.trim_end().strip_suffix('*')?;
        let (_, level) = selected.split_once(':')?;
        let speed = level.trim();
        let split = speed.len().checked_sub(3)?;
        let (number, unit) = (speed.get(..split)?, speed.get(split..)?);
        unit.eq_ignore_ascii_case("mhz").then_some(())?;
        Some(number.trim().parse::<u64>().ok()? as f64)
    })
}

pub(super) fn sample(row: &mut GpuSample, device: &Path) {
    let Ok(data) = fs::read(device.join("gpu_metrics")) else {
        return;
    };
    // kgd_pp_interface.h: gpu_metrics_v1_1 through v1_3 have the same
    // initial layout. v1_0 and v1_4+ use different offsets and units.
    let [low, high, 1, 1..=3, ..] = data.as_slice() else {
        return;
    };
    if usize::from(u16::from_ne_bytes([*low, *high])) != data.len() || data.len() < 96 {
        return;
    }
    let value = |offset: usize| {
        let number = u16::from_ne_bytes([data[offset], data[offset + 1]]);
        (number != u16::MAX).then_some(f64::from(number))
    };
    let activity = |offset| value(offset).filter(|busy| *busy <= 100.0);
    row.temperature = value(4);
    row.hotspot = value(6);
    row.memory_temperature = value(8);
    row.utilization = activity(16).or_else(|| percent(device, "gpu_busy_percent"));
    row.engine("Graphics", row.utilization);
    row.engine(
        "Memory controller",
        activity(18).or_else(|| percent(device, "mem_busy_percent")),
    );
    row.engine("Video", activity(20));
    row.watts = value(22);
    row.mhz = value(54);
    row.memory_mhz = value(58);
    row.fan_rpm = value(72);
}

#[test]
fn amd_models_distinguish_revisions_of_the_same_pci_device() {
    let names = "744C, C8, AMD Radeon RX 7900 XTX\n744C, CC, AMD Radeon RX 7900 XT\n";
    assert_eq!(
        lookup(names, "744c", "cc").as_deref(),
        Some("AMD Radeon RX 7900 XT")
    );
    assert_eq!(lookup(names, "744c", "ff"), None);
}
