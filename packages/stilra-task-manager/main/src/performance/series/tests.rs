use super::*;
use crate::metrics::{details::Disk, gpu::GpuSample};

#[test]
fn empty_history_does_not_make_up_a_reading() {
    for metric in [
        Metric::Cpu,
        Metric::Memory,
        Metric::Disk,
        Metric::Network,
        Metric::Gpu,
    ] {
        let board = Dashboard::new(metric, None, &[]);
        assert!(board.main.samples.is_empty());
        assert_eq!(board.main.reading(None), "—");
        assert!(board.main.max > 0.0);
    }
}

#[test]
fn processor_graphs_follow_ids_across_hotplug() {
    let history = [
        vec![(0, Some(99.)), (7, Some(12.))],
        vec![(4, None), (7, Some(40.))],
    ]
    .map(|cores| {
        Arc::new(DetailPoint {
            cores,
            ..DetailPoint::default()
        })
    });
    let dashboard = Dashboard::new(Metric::Cpu, None, &history);
    assert_eq!(dashboard.extra[0].title, "CPU 4");
    assert_eq!(dashboard.extra[0].samples, [None, None]);
    assert_eq!(dashboard.extra[1].samples, [Some(12.), Some(40.)]);
}

#[test]
fn disks_with_new_names_have_gaps_in_historical_data() {
    let history = ["sda", "sdb"].map(|name| {
        let mut sample = DetailPoint::default();
        sample.devices.disks.push(Disk {
            name: name.into(),
            read: Some(2048.),
            ..Disk::default()
        });
        Arc::new(sample)
    });
    let dashboard = Dashboard::new(Metric::Disk, None, &history);
    assert_eq!(dashboard.extra[0].title, "sdb · Read");
    assert_eq!(dashboard.extra[0].samples, [None, Some(2048.)]);
}

#[test]
fn selected_gpu_stays_bound_to_the_same_device_and_engine() {
    let device = |id: &str, utilization| GpuSample {
        id: id.into(),
        name: id.into(),
        utilization: Some(utilization),
        engines: vec![("Video".into(), Some(utilization))],
        ..GpuSample::default()
    };
    let history = [
        vec![device("B", 1.)],
        vec![device("A", 20.), device("B", 3.)],
        vec![device("B", 4.), device("A", 25.)],
    ]
    .map(|gpus| {
        Arc::new(DetailPoint {
            gpus,
            ..DetailPoint::default()
        })
    });
    let dashboard = Dashboard::new(Metric::Gpu, Some("A"), &history);
    assert_eq!(dashboard.main.samples, [None, Some(20.), Some(25.)]);
    assert_eq!(dashboard.extra[0].samples, dashboard.main.samples);
    assert_eq!(dashboard.graphs[0].reading(None), "—");
}

#[test]
fn readings_distinguish_chart_values_from_capacity() {
    let history = [Arc::new(DetailPoint {
        swap_total: Some(8_000_000_000),
        swap_used: Some(624_000_000),
        ..DetailPoint::default()
    })];
    let dashboard = Dashboard::new(Metric::Memory, None, &history);
    let swap = &dashboard.graphs[1];
    let value = swap.samples[0];
    assert_eq!(swap.format(value), "624 MB");
    assert_eq!(swap.reading(value), "624 MB / 8 GB");
}

#[test]
fn idle_throughput_axis_has_three_distinct_labels_in_the_same_unit() {
    for metric in [Metric::Disk, Metric::Network] {
        let board = Dashboard::new(metric, None, &[Arc::new(DetailPoint::default())]);
        assert_eq!(
            [0., 0.5, 1.].map(|v| board.main.format(Some(v * board.main.max))),
            ["0 KB/s", "1 KB/s", "2 KB/s"]
        );
    }
}

#[test]
fn devices_join_by_name_across_disappearing_rows() {
    let history = [["a", "b", "e"], ["b", "c", "d"]].map(|names| {
        let mut p = DetailPoint::default();
        p.devices.disks = names
            .map(|name| Disk {
                name: name.into(),
                read: Some(f64::from(name.as_bytes()[0])),
                latency_ms: Some(2.),
                ..Default::default()
            })
            .into();
        Arc::new(p)
    });
    let board = Dashboard::new(Metric::Disk, None, &history);
    assert_eq!(board.extra[0].samples, [Some(98.), Some(98.)]);
    assert_eq!(board.extra[7].samples, [None, Some(2.)]);
    assert_eq!(board.extra[8].samples, [None, Some(100.)]);
}
