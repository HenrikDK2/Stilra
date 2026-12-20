//! Optional device-wide telemetry from Linux DRM and hardware monitors.
#[derive(Clone, Debug, Default)]
pub struct GpuSample {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub utilization: Option<f64>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub shared_used: Option<u64>,
    pub shared_total: Option<u64>,
    pub temperature: Option<f64>,
    pub hotspot: Option<f64>,
    pub memory_temperature: Option<f64>,
    pub fan_rpm: Option<f64>,
    pub mhz: Option<f64>,
    pub memory_mhz: Option<f64>,
    pub watts: Option<f64>,
    pub engines: Vec<(String, Option<f64>)>,
}

#[derive(Default)]
pub struct GpuSampler {
    names: BTreeMap<String, (String, String, bool)>,
    nvidia: nvidia::Query,
    nvidia_asleep: bool,
}

mod amd;
mod nvidia;
#[cfg(test)]
mod tests;

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

impl GpuSampler {
    pub(super) fn shutdown_guard(&self) -> impl Drop + use<> {
        self.nvidia.shutdown_guard()
    }

    pub fn sample(&mut self) -> Vec<GpuSample> {
        let mut cards = self.cards(Path::new("/sys/class/drm"));
        self.nvidia.sample(&mut cards, self.nvidia_asleep);
        cards
    }

    fn cards(&mut self, root: &Path) -> Vec<GpuSample> {
        self.nvidia_asleep = false;
        let mut cards = Vec::new();
        for path in numbered(root, "card") {
            let device = path.join("device");
            let Ok(properties) = fs::read_to_string(device.join("uevent")) else {
                continue;
            };
            let property = |key| properties.lines().find_map(|line| line.strip_prefix(key));
            let driver = property("DRIVER=").unwrap_or_default();
            if matches!(driver, "simple-framebuffer" | "efi-framebuffer") {
                continue;
            }
            let node = path.file_name().unwrap_or_default().to_string_lossy();
            let id = property("PCI_SLOT_NAME=").unwrap_or(&node);
            let pci = property("PCI_ID=").unwrap_or_default();
            let active = active(&device);
            self.nvidia_asleep |= driver == "nvidia" && !active;
            let name = self.names.entry(id.to_owned()).or_default();
            if name.0 != properties || name.1.is_empty() || (active && !name.2) {
                *name = (
                    properties.clone(),
                    model(&device, id, pci, driver, active),
                    active,
                );
            }
            let mut row = GpuSample {
                id: id.to_owned(),
                driver: driver.to_owned(),
                name: name.1.clone(),
                ..GpuSample::default()
            };
            if active {
                read_active(&mut row, &path, &device);
            }
            cards.push(row);
        }
        self.names
            .retain(|id, _| cards.iter().any(|row| row.id == *id));
        cards
    }
}

fn numbered(root: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let index = name
            .to_str()
            .and_then(|value| value.strip_prefix(prefix))
            .and_then(|suffix| suffix.parse::<u32>().ok());
        if let Some(index) = index {
            entries.insert(index, entry.path());
        }
    }
    entries.into_values().collect()
}

// Reading telemetry on a runtime-suspended discrete card can power it on.
// Some platforms without runtime PM omit runtime_status entirely.
fn active(device: &Path) -> bool {
    match fs::read_to_string(device.join("power/runtime_status")) {
        Ok(status) => matches!(status.trim(), "active" | "unsupported"),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

fn model(device: &Path, id: &str, pci: &str, driver: &str, active: bool) -> String {
    if active && let Some(product) = read(device, "product_name") {
        return product;
    }
    if driver == "amdgpu"
        && let Some(name) = amd::model(device, pci)
    {
        return name;
    }
    if !id.contains('/')
        && let Ok(properties) = fs::read_to_string(format!("/run/udev/data/+pci:{id}"))
        && let Some(name) = properties
            .lines()
            .find_map(|line| line.strip_prefix("E:ID_MODEL_FROM_DATABASE="))
        && !name.is_empty()
    {
        return name.to_owned();
    }
    let brand = match driver {
        "i915" | "xe" => "Intel",
        "amdgpu" | "radeon" => "AMD",
        "nvidia" | "nouveau" => "NVIDIA",
        "" => "GPU",
        name => name,
    };
    let code = pci.split_once(':').map_or(id, |(_, chip)| chip);
    format!("{brand} {code}")
}

fn read(directory: &Path, name: &str) -> Option<String> {
    let text = fs::read_to_string(directory.join(name)).ok()?;
    let value = text.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn number(directory: &Path, name: &str) -> Option<u64> {
    fs::read_to_string(directory.join(name))
        .ok()?
        .trim()
        .parse()
        .ok()
}

fn read_active(row: &mut GpuSample, card: &Path, device: &Path) {
    row.vram_used = number(device, "mem_info_vram_used");
    row.vram_total = number(device, "mem_info_vram_total").filter(|bytes| *bytes != 0);
    row.shared_used = number(device, "mem_info_gtt_used");
    row.shared_total = number(device, "mem_info_gtt_total").filter(|bytes| *bytes != 0);
    if row.driver == "amdgpu" {
        amd::sample(row, device);
    }
    if row.utilization.is_none() {
        row.utilization = percent(device, "gpu_busy_percent");
    }
    if row.engines.is_empty() {
        row.engine("Graphics", row.utilization);
        row.engine("Memory controller", percent(device, "mem_busy_percent"));
    }
    for monitor in numbered(&device.join("hwmon"), "hwmon") {
        hwmon(row, &monitor);
    }
    if row.mhz.is_none() {
        let mhz = match row.driver.as_str() {
            "i915" => {
                number(card, "gt_act_freq_mhz").or_else(|| number(card, "gt/gt0/rps_act_freq_mhz"))
            }
            "xe" => number(device, "tile0/gt0/freq0/act_freq"),
            _ => None,
        };
        row.mhz = mhz.map(|value| value as f64);
    }
    if row.driver == "amdgpu" {
        row.mhz = row.mhz.or_else(|| amd::clock(device, "pp_dpm_sclk"));
        row.memory_mhz = row.memory_mhz.or_else(|| amd::clock(device, "pp_dpm_mclk"));
    }
}

fn percent(device: &Path, file: &str) -> Option<f64> {
    number(device, file)
        .filter(|value| *value <= 100)
        .map(|value| value as f64)
}

impl GpuSample {
    fn engine(&mut self, name: &str, activity: Option<f64>) {
        if activity.is_some() {
            self.engines.push((name.to_owned(), activity));
        }
    }
}

fn hwmon(row: &mut GpuSample, monitor: &Path) {
    let scaled = |name, divisor| Some(number(monitor, name)? as f64 / divisor);
    row.temperature = row.temperature.or_else(|| scaled("temp1_input", 1000.0));
    if row.driver == "amdgpu" {
        row.hotspot = row.hotspot.or_else(|| scaled("temp2_input", 1000.0));
        row.memory_temperature = row
            .memory_temperature
            .or_else(|| scaled("temp3_input", 1000.0));
    }
    row.watts = row
        .watts
        .or_else(|| scaled("power1_average", 1e6))
        .or_else(|| scaled("power1_input", 1e6));
    row.mhz = row.mhz.or_else(|| scaled("freq1_input", 1e6));
    row.memory_mhz = row.memory_mhz.or_else(|| scaled("freq2_input", 1e6));
    row.fan_rpm = row.fan_rpm.or_else(|| scaled("fan1_input", 1.0));
}
