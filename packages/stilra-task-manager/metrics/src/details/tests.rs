use super::*;

const START: &str = "8 0 sda 5 0 11 1 4 2 9 2 0 10 0
8 1 sda1 5 0 11 1 4 2 9 2 0 10 0";
const NEXT: &str = "8 0 sda 7 0 21 9 6 2 15 6 2 510 0
8 16 sdb 100 0 2000 0 0 0 0 0 1 0 0";

#[test]
fn disk_rates_count_whole_devices_and_ignore_new_baselines() {
    let old = parse_disks(START, |name| name == "sda");
    assert_eq!(old.len(), 1);
    let new = parse_disks(NEXT, |_| true);
    let (disk, rows) = disk_rates(&new, &old, 2.0);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].read, None);
    assert_eq!(disk.read, Some(2560.0));
    assert_eq!(disk.write, Some(1536.0));
    assert_eq!(disk.iops, Some(2.0));
    assert_eq!(disk.activity, Some(25.0));
    assert_eq!(disk.latency_ms, Some(3.0));
    assert_eq!(disk.queue, Some(3));
    assert_eq!(disk_rates(&old, &new, 2.0).0.read, None);
    assert_eq!(disk_rates(&new, &old, 0.0).0.iops, None);
    assert_eq!(disk_rates(&new, &new, 2.0).0.latency_ms, None);
}

#[test]
fn combined_latency_weights_each_completed_request_once() {
    let old = parse_disks(
        "8 0 sda 0 0 0 0 0 0 0 0 0 0 0
8 16 sdb 0 0 0 0 0 0 0 0 0 0 0",
        |_| true,
    );
    let new = parse_disks(
        "8 0 sda 1 0 2 90 0 0 0 0 0 90 0
8 16 sdb 9 0 90 10 0 0 0 0 0 10 0",
        |_| true,
    );
    let (disk, _) = disk_rates(&new, &old, 1.0);
    assert_eq!(disk.latency_ms, Some(10.0));
    assert_eq!(disk.activity, Some(9.0));
}

#[test]
fn network_rates_exclude_loopback_and_reject_resets() {
    let old = parse_network(
        "headers\ncolumns\n lo: 30 1 2 3 4 5 6 7 30 9 1 1
 eth0: 42 1 2 3 4 5 6 7 80 9 1 1",
    );
    assert_eq!(old.len(), 1);
    let new = parse_network("headers\ncolumns\n eth0: 62 3 3 4 0 0 0 0 90 15 5 6");
    let (net, rows) = network_rates(&new, &old, 2.0);
    assert_eq!(rows[0].name, "eth0");
    assert_eq!(net.receive, Some(10.0));
    assert_eq!(net.send, Some(5.0));
    assert_eq!(net.packets, Some(4.0));
    assert_eq!(net.errors, Some(8));
    assert_eq!(net.dropped, Some(10));
    assert_eq!(network_rates(&old, &new, 1.0).0.receive, None);
    assert_eq!(network_rates(&new, &new, 0.0).0.send, None);
    assert_eq!(network_rates(&BTreeMap::new(), &old, 1.0).0.errors, None);
}
