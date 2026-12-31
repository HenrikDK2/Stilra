#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn frame(function: &str, place: &str) -> Frame {
    Frame {
        function: function.into(),
        place: place.into(),
    }
}

#[test]
fn inline_chains_keep_their_order_and_unnamed_functions_are_left_out() {
    let chains = parse(
        "0x0000000000001000\ninner\n/src/a.rs:3\nouter\n/src/b.rs:9 (discriminator 2)\n\
         0x0000000000002000\n??\n??:0\n0x0000000000003000\nalone\n??:?\n",
    );

    assert_eq!(
        chains[&0x1000],
        [
            frame("inner", "/src/a.rs:3"),
            frame("outer", "/src/b.rs:9 (discriminator 2)")
        ]
    );
    assert!(!chains.contains_key(&0x2000));
    assert_eq!(chains[&0x3000], [frame("alone", "??:?")]);
}

#[test]
fn untrusted_paths_never_reach_addr2line() {
    for bad in ["@/etc/passwd", "--help", "relative.so", "/tmp", "/dev/null"] {
        assert_eq!(
            lookup(Path::new(bad), &[0x10]),
            Err(Failure::InvalidPath),
            "{bad}"
        );
    }
}

#[test]
fn every_requested_binary_gets_its_own_answer() {
    let own = std::env::current_exe().unwrap();
    let mut requests = Requests::default();
    requests.add(&own, [0x10]);
    requests.add(&own, [0x10, 0x20]);

    for index in 0..9 {
        requests.add(Path::new(&format!("/missing/{index}")), [0x10]);
    }

    assert_eq!(requests.0[&own].len(), 2);
    let answers = requests.answer();
    assert!(answers.of(&own).unwrap().is_ok());
    assert_eq!(
        answers.of(Path::new("/missing/8")),
        Some(Err(&Failure::InvalidPath))
    );
    assert_eq!(answers.of(Path::new("/never/asked")), None);
}
