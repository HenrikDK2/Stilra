#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;
use std::fmt::Write as _;
use std::fs;

const NODE: u64 = 0x1234abcdef;
const OTHER: u64 = 0x00000000ab;

// Shape of a 1.16.0 daemon: global series first, then per-peer series.
const CURRENT: &str = r#"# HELP zt_packet ZeroTier packet type counts
# TYPE zt_packet counter
zt_packet{direction="tx",packet_type="hello"} 29
zt_num_networks 1
zt_network_packets{accepted="yes",direction="rx",network_id="8056c2e21c000001"} 634
zt_peer_latency_sum{node_id="1234abcdef"} 518
zt_peer_latency_count{node_id="1234abcdef"} 54
zt_peer_latency_bucket{node_id="1234abcdef",le="10"} 35
zt_peer_path_count{node_id="1234abcdef",status="dead"} 0
zt_peer_path_count{node_id="1234abcdef",status="alive"} 3
zt_peer_packets{node_id="1234abcdef",direction="rx"} 77
zt_peer_packets{direction="tx",node_id="1234abcdef"} 99
zt_peer_latency_sum{node_id="00000000ab"} 65535
zt_peer_latency_count{node_id="00000000ab"} 1
zt_peer_path_count{node_id="00000000ab",status="alive"} 0
zt_peer_path_count{node_id="00000000ab",status="dead"} 2
"#;

#[test]
fn current_daemon_output_yields_path_latency_and_activity_counters() {
    let metrics = parse(CURRENT.as_bytes()).unwrap();
    assert_eq!(metrics.peers.len(), 2);
    let peer = metrics.peers[&NODE];
    assert_eq!(
        peer,
        Peer {
            alive: 3,
            dead: 0,
            latency_sum: 518,
            latency_count: 54,
            received: 77
        }
    );
    assert_eq!(peer.latency_ms(None), Some(9));
    let unreachable = metrics.peers[&OTHER];
    assert_eq!((unreachable.alive, unreachable.dead), (0, 2));
    assert_eq!(
        unreachable.latency_ms(None),
        None,
        "the sentinel is not a latency"
    );
}

#[test]
fn older_status_words_and_label_order_are_accepted() {
    let text = "zt_peer_path_count{status=\"active\",node_id=\"1234abcdef\"} 2\n\
                zt_peer_path_count{status=\"inactive\",node_id=\"1234abcdef\"} 1\n\
                zt_peer_path_count{status=\"mystery\",node_id=\"1234abcdef\"} 9\n";
    let peer = parse(text.as_bytes()).unwrap().peers[&NODE];
    assert_eq!((peer.alive, peer.dead), (2, 1));
}

#[test]
fn latency_uses_the_window_since_the_previous_sample() {
    let old = Peer {
        latency_sum: 100,
        latency_count: 10,
        ..Peer::default()
    };
    let new = Peer {
        latency_sum: 160,
        latency_count: 12,
        ..old
    };
    assert_eq!(new.latency_ms(Some(&old)), Some(30));
    assert_eq!(new.latency_ms(Some(&new)), None, "no new samples");
    let reset = Peer {
        latency_sum: 5,
        latency_count: 20,
        ..old
    };
    assert_eq!(reset.latency_ms(Some(&new)), None, "counter went backwards");
    let sentinel = Peer {
        latency_sum: 160 + 65535,
        latency_count: 13,
        ..old
    };
    assert_eq!(sentinel.latency_ms(Some(&new)), None);
    assert_eq!(Peer::default().latency_ms(None), None);
}

#[test]
fn escaped_and_hostile_labels_cannot_forge_a_peer() {
    let text = "zt_peer_path_count{packet=\"a\\\"b\",node_id=\"1234abcdef\",status=\"alive\"} 1\n\
                zt_peer_path_count{note=\"node_id=\\\"00000000ab\\\"\",node_id=\"1234abcdef\",status=\"dead\"} 4\n\
                zt_peer_path_count{node_id=\"nothex!!!!\",status=\"alive\"} 1\n\
                zt_peer_path_count{node_id=\"1234abcdef00\",status=\"alive\"} 1\n";
    let metrics = parse(text.as_bytes()).unwrap();
    assert_eq!(metrics.peers.len(), 1);
    assert_eq!(metrics.peers[&NODE].alive, 1);
    assert_eq!(metrics.peers[&NODE].dead, 4);
}

#[test]
fn damaged_lines_are_skipped_without_losing_good_ones() {
    let text = "zt_peer_path_count{node_id=\"1234abcdef\",status=\"alive\"} NaN\n\
                zt_peer_path_count{node_id=\"1234abcdef\",status=\"alive\"} -3\n\
                zt_peer_path_count{node_id=\"1234abcdef\",status=\"alive\"} +Inf\n\
                zt_peer_path_count{node_id=\"1234abcdef\",status=\"alive\" 3\n\
                zt_peer_path_count{node_id=\"1234abcdef\"\n\
                {\n\
                }}}}\n\
                zt_peer_path_count{node_id=\"1234abcdef\",status=\"alive\"} 2 1700000000\r\n";
    let metrics = parse(text.as_bytes()).unwrap();
    assert_eq!(metrics.peers[&NODE].alive, 2);
}

#[test]
fn files_without_any_sample_are_invalid_not_empty_networks() {
    for bad in [
        "",
        "\n\n",
        "# only comments\n# TYPE x gauge\n",
        "not prometheus at all",
    ] {
        assert_eq!(parse(bad.as_bytes()), Err(Unavailable::Invalid), "{bad:?}");
    }
    assert_eq!(parse(&[0xff, 0xfe, 0x00]), Err(Unavailable::Invalid));
    // Global series alone (peer metrics compiled out) is a valid file with no peers.
    let global = parse(b"zt_num_networks 1\n").unwrap();
    assert!(global.peers.is_empty());
}

#[test]
fn an_unbounded_peer_population_is_refused() {
    let mut text = String::new();
    for node in 0..=4096u64 {
        let _ = writeln!(
            text,
            "zt_peer_path_count{{node_id=\"{node:010x}\",status=\"alive\"}} 1"
        );
    }
    assert_eq!(parse(text.as_bytes()), Err(Unavailable::Invalid));
}

#[test]
fn counters_larger_than_the_native_width_do_not_wrap() {
    let text = "zt_peer_latency_sum{node_id=\"1234abcdef\"} 1e30\n\
                zt_peer_latency_count{node_id=\"1234abcdef\"} 1\n\
                zt_peer_path_count{node_id=\"1234abcdef\",status=\"alive\"} 4294967296\n";
    let peer = parse(text.as_bytes()).unwrap().peers[&NODE];
    assert_eq!(peer.latency_sum, u64::MAX);
    assert_eq!(peer.latency_ms(None), None);
    assert_eq!(peer.alive, u32::MAX);

    let huge_count = Peer {
        latency_sum: u64::MAX / 2,
        latency_count: u64::MAX / 4,
        ..Peer::default()
    };
    assert_eq!(huge_count.latency_ms(None), Some(2));
}

#[test]
fn every_prefix_of_a_real_file_parses_without_panicking() {
    for end in 0..=CURRENT.len() {
        if CURRENT.is_char_boundary(end) {
            let _ = parse(&CURRENT.as_bytes()[..end]);
        }
    }
}

#[test]
fn stale_missing_and_oversized_files_are_unavailable() {
    let dir = std::env::temp_dir().join(format!("stilra-metrics-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("metrics.prom");
    assert_eq!(read(&path, SystemTime::now()), Err(Unavailable::Missing));

    fs::write(&path, CURRENT).unwrap();
    let now = SystemTime::now();
    assert!(read(&path, now).is_ok());
    assert!(read(&path, now + FRESH - Duration::from_secs(1)).is_ok());
    assert_eq!(
        read(&path, now + FRESH + Duration::from_secs(5)),
        Err(Unavailable::Stale)
    );
    assert!(
        read(&path, now - Duration::from_secs(3600)).is_ok(),
        "clock set back"
    );

    fs::write(&path, vec![b'#'; (LIMIT + 1) as usize]).unwrap();
    assert_eq!(read(&path, SystemTime::now()), Err(Unavailable::Invalid));
    assert_eq!(read(&dir, SystemTime::now()), Err(Unavailable::Missing));
    fs::remove_dir_all(&dir).unwrap();
}
