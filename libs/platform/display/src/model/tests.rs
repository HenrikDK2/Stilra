use crate::{
    Capabilities, Field, Luminance, Range, RangeSource, Source, lookup,
    model::{DEFAULT_SDR_MAX_NITS, TABLE},
};

fn field<T>(value: T) -> Field<T> {
    Field {
        value,
        source: Source::Edid,
    }
}

fn caps(manufacturer: &str, name: &str) -> Capabilities {
    Capabilities {
        manufacturer: Some(field(manufacturer.to_owned())),
        name: Some(field(name.to_owned())),
        ..Capabilities::default()
    }
}

fn displayid(full: f64) -> Option<Field<Luminance>> {
    Some(field(Luminance {
        full_nits: Some(full),
        peak_nits: Some(1000.),
        min_nits: None,
    }))
}

#[test]
fn white_interpolates_between_min_and_max() {
    let range = Range {
        min: 60.,
        max: 350.,
        source: RangeSource::Default,
    };

    assert_eq!(range.white(0, 100), 60.);
    assert_eq!(range.white(100, 100), 350.);
    assert_eq!(range.white(40, 100), 176.);
    assert_eq!(range.white(250, 100), 350., "a reading above max clamps");
    assert_eq!(range.white(5, 0), 350., "a zero max reads as full");
}

#[test]
fn table_row_is_found_by_manufacturer_and_name() {
    let row = lookup(&caps("SAM", "C49G95T")).expect("g9");

    assert_eq!((row.sdr_min, row.sdr_max), (60., 350.));
    assert_eq!(row.basis, "published, unmeasured");
    assert!(lookup(&caps("SAM", "C27G55T")).is_none());
    assert!(lookup(&caps("DEL", "C49G95T")).is_none());
    assert!(lookup(&Capabilities::default()).is_none());
    assert!(
        TABLE
            .iter()
            .all(|row| row.sdr_min < row.sdr_max && row.sdr_min > 0.)
    );
}

#[test]
fn range_tiers_are_table_displayid_edid_default() {
    let mut caps = caps("SAM", "C49G95T");
    caps.displayid_luminance = displayid(500.);
    caps.hdr.frame_average_nits = Some(field(400.));
    assert_eq!(Range::of(&caps).source, RangeSource::Table(TABLE[0].label));

    caps.name = None;
    let range = Range::of(&caps);
    assert_eq!(
        (range.source, range.max, range.min),
        (RangeSource::DisplayId, 500., 75.)
    );

    caps.displayid_luminance = None;
    let range = Range::of(&caps);
    assert_eq!(
        (range.source, range.max, range.min),
        (RangeSource::FrameAverage, 400., 60.)
    );

    caps.hdr.frame_average_nits = None;
    let range = Range::of(&caps);
    assert_eq!(
        (range.source, range.max),
        (RangeSource::Default, DEFAULT_SDR_MAX_NITS)
    );
    assert_eq!(range.describe(), "default 45..300");
}
