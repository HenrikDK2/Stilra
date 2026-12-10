//! `stilra hdr` on a running compositor: the runtime switch follows on|off|toggle,
//! rejects unknown outputs and removed words without changing state, keeps every
//! `hdr-metadata` value in HDR, and never rewrites the config.

use stilra_journey::{Clock, Journey, Meta, Options, hdr};

const HDR_SWITCH: Meta = Meta {
    name: "hdr_switch",
    risk: "a runtime `stilra hdr` switch does not change the output's signalling, a rejected \
           word or unknown output changes state, an `hdr-metadata` value drops HDR, or a \
           runtime switch rewrites the user config",
    doc: "docs/behavior/behavior-display.md#hdr",
    paths: &[
        "packages/wm/wm/src/ctl",
        "packages/wm/wm/src/backend/kms/plan",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/hdr_cases.py switch (case hdr-switch) and \
               scripts/journey/hdr_metadata.py (case hdr-metadata); the `stilra` CLI \
               transport is replaced by the control line protocol in process",
};

/// Words `stilra hdr` no longer takes (hdr_metadata.py `REMOVED`, hdr_cases.py).
const REFUSED: &[&str] = &[
    "metadata none",
    "white 250",
    "white 350",
    "gamut srgb",
    "report",
    "ab",
    "compare",
    "status --verbose",
    "on --verbose",
    "automatic",
];

fn mode(status: &str) -> &'static str {
    match (status.contains("mode=HDR"), status.contains("mode=SDR")) {
        (true, false) => "HDR",
        (false, true) => "SDR",
        _ => panic!("no single mode in {status:?}"),
    }
}

fn metadata(journey: &mut Journey) {
    for value in ["average", "content", "none"] {
        let text = hdr::config(Some("yes"), &format!(" hdr-metadata = {value}\n"), "");
        assert_eq!(journey.configure(&text), Vec::<String>::new(), "{value}");
        let status = journey.hdr_status();
        assert_eq!(mode(&status), "HDR", "hdr-metadata = {value}: {status}");
        assert!(
            journey.signals_hdr(),
            "hdr-metadata = {value} left HDR signalling"
        );
    }

    let invalid = hdr::config(Some("yes"), " hdr-metadata = loud\n", "");
    assert!(
        !journey.configure(&invalid).is_empty(),
        "an invalid hdr-metadata value is no config error"
    );
}

fn switch(journey: &mut Journey) {
    let config = std::fs::read(wm::testing::Fixture::config_path()).expect("config");
    let status = journey.hdr_status();
    assert_eq!(
        mode(&status),
        "HDR",
        "hdr = yes on the HDR fixture: {status}"
    );

    for words in ["on NO-SUCH-OUTPUT", "auto NO-SUCH-OUTPUT"] {
        let error = journey.hdr(words).expect_err(words);
        assert!(error.contains("unknown output"), "{words}: {error}");
    }

    assert_eq!(
        journey.hdr_status(),
        status,
        "a rejected switch changed state"
    );

    let toggled = journey.hdr("toggle").expect("toggle");
    assert_eq!(mode(&toggled), "SDR", "toggle from HDR: {toggled}");
    assert!(toggled.contains("override=runtime"), "{toggled}");
    journey.frames(1);
    assert!(!journey.signals_hdr(), "toggle to SDR kept PQ signalling");
    assert_eq!(mode(&journey.hdr_status()), "SDR");

    let on = journey.hdr("on").expect("on");
    assert_eq!(mode(&on), "HDR", "on: {on}");
    journey.frames(1);
    assert!(journey.signals_hdr(), "on did not restore PQ signalling");

    let steady = journey.hdr_status();

    for words in REFUSED {
        let error = journey.hdr(words).expect_err(words);
        assert!(error.contains("usage"), "{words}: {error}");
        assert_eq!(
            journey.hdr_status(),
            steady,
            "refused `{words}` changed state"
        );
    }

    for words in ["auto", "on", "off", "toggle", "toggle"] {
        journey
            .hdr(words)
            .unwrap_or_else(|e| panic!("{words}: {e}"));
    }

    let after = std::fs::read(wm::testing::Fixture::config_path()).expect("config");
    assert!(after == config, "a runtime mode switch rewrote the config");
}

#[test]
fn hdr_switch() {
    stilra_journey::run(&HDR_SWITCH, Options::default(), |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        metadata(journey);
        let text = hdr::config(Some("yes"), "", "");
        assert_eq!(journey.configure(&text), Vec::<String>::new());
        switch(journey);
    });
}

stilra_journey::catalog!(HDR_SWITCH);
