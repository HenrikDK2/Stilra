#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
};
use stilra_test::Sandbox;

fn write(path: &Path, file: &str, data: impl AsRef<[u8]>) {
    let output = path.join(file);
    fs::create_dir_all(output.parent().unwrap()).unwrap();
    fs::write(output, data).unwrap();
}

fn fixture(root: &Path, card: &str, driver: &str, slot: &str) -> PathBuf {
    let device = root.join(card).join("device");
    write(
        &device,
        "uevent",
        format!("DRIVER={driver}\nPCI_SLOT_NAME={slot}\n"),
    );
    write(&device, "power/runtime_status", "active\n");
    device
}

#[test]
fn separates_cards_and_memory_pools_and_ignores_connectors() {
    let root = Sandbox::new("task-gpu");
    let device = fixture(root.path(), "card1", "amdgpu", "0000:03:00.0");
    fixture(root.path(), "card1-DP-1", "amdgpu", "0000:03:00.0");
    fixture(root.path(), "renderD128", "amdgpu", "0000:03:00.0");
    fixture(root.path(), "card0", "i915", "0000:00:02.0");
    write(root.path(), "card0/gt_act_freq_mhz", "450\n");
    write(&device, "mem_info_vram_used", "0");
    write(&device, "mem_info_vram_total", "25769803776\n");
    write(&device, "mem_info_gtt_used", "2000");
    write(&device, "mem_info_gtt_total", "5000");
    write(&device, "gpu_busy_percent", "65");
    write(&device, "mem_busy_percent", "101");
    write(&device, "hwmon/hwmon0/temp1_input", "41350");
    write(&device, "hwmon/hwmon0/freq1_input", "1015000000");
    write(&device, "hwmon/hwmon0/power1_average", "27500000");
    write(&device, "pp_dpm_mclk", "0: 96Mhz\n1: 456Mhz *\n2: 1000Mhz");
    let mut sampler = GpuSampler::default();
    let rows = sampler.cards(root.path());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].mhz, Some(450.0));
    assert_eq!(rows[0].vram_used, None);
    assert_eq!(rows[0].utilization, None);
    let graphics = &rows[1];
    assert_eq!(graphics.id, "0000:03:00.0");
    assert_eq!(graphics.vram_used, Some(0));
    assert_eq!(graphics.vram_total, Some(25_769_803_776));
    assert_eq!(graphics.shared_used, Some(2000));
    assert_eq!(graphics.shared_total, Some(5000));
    assert_eq!(graphics.utilization, Some(65.0));
    assert_eq!(graphics.temperature, Some(41.35));
    assert_eq!(graphics.watts, Some(27.5));
    assert_eq!(graphics.mhz, Some(1015.0));
    assert_eq!(graphics.memory_mhz, Some(456.0));
    assert_eq!(graphics.engines, vec![("Graphics".into(), Some(65.0))]);
    write(&device, "power/runtime_status", "suspended");
    fs::remove_dir_all(root.join("card0")).unwrap();
    let rows = sampler.cards(root.path());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, graphics.id);
    assert_eq!(rows[0].mhz, None);
    assert_eq!(rows[0].utilization, None);
    assert_eq!(rows[0].vram_total, None);
    assert!(rows[0].engines.is_empty());
}

#[test]
fn amd_activity_checks_the_binary_layout_and_missing_sentinel() {
    let root = Sandbox::new("task-amd");
    let device = fixture(root.path(), "card0", "amdgpu", "0000:03:00.0");
    let mut bytes = [0xff_u8; 120];
    bytes[..2].copy_from_slice(&120_u16.to_ne_bytes());
    bytes[2..4].copy_from_slice(&[1, 3]);
    for (offset, number) in [
        (6, 73_u16),
        (16, 95),
        (18, 30),
        (20, 0),
        (22, 305),
        (72, 1960),
    ] {
        bytes[offset..offset + 2].copy_from_slice(&number.to_ne_bytes());
    }
    write(&device, "gpu_metrics", bytes);
    let mut sampler = GpuSampler::default();
    let rows = sampler.cards(root.path());
    let card = &rows[0];
    assert_eq!(card.utilization, Some(95.0));
    assert_eq!(card.hotspot, Some(73.0));
    assert_eq!(card.memory_temperature, None);
    assert_eq!(card.watts, Some(305.0));
    assert_eq!(card.fan_rpm, Some(1960.0));
    assert_eq!(card.engines.len(), 3);
    assert_eq!(card.engines[2].1, Some(0.0));
    write(&device, "gpu_metrics", &bytes[..80]);
    assert!(sampler.cards(root.path())[0].engines.is_empty());
    bytes[3] = 4;
    write(&device, "gpu_metrics", bytes);
    assert!(sampler.cards(root.path())[0].engines.is_empty());
}

#[test]
fn amd_clock_reads_the_selected_level_in_any_unit_case() {
    let root = Sandbox::new("task-amd-clock");
    let device = root.path();
    for (data, expected) in [
        ("0: 500Mhz\n1: 1800Mhz *\n", Some(1800.0)),
        ("0: 96MHZ *\n", Some(96.0)),
        ("0: 96 mhz *\n", Some(96.0)),
        ("0: 96GHz *\n", None),
        ("0: hz *\n", None),
        ("0: 9é *\n", None),
        ("0: 500Mhz\n", None),
    ] {
        write(device, "pp_dpm_sclk", data);
        assert_eq!(amd::clock(device, "pp_dpm_sclk"), expected, "{data:?}");
    }
}

#[test]
fn sleeping_card_reads_product_once_on_first_activation() {
    let root = Sandbox::new("sleeping-product");
    let device = fixture(root.path(), "card0", "amdgpu", "0000:03:00.0");
    write(&device, "power/runtime_status", "suspended");
    write(&device, "product_name", "real");
    let mut sample = GpuSampler::default();
    assert_ne!(sample.cards(root.path())[0].name, "real");
    write(&device, "power/runtime_status", "active");
    assert_eq!(sample.cards(root.path())[0].name, "real");
    write(&device, "product_name", "changed");
    assert_eq!(sample.cards(root.path())[0].name, "real");
}
