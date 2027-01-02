//! What the parametric image description creator accepts from clients.

use params::Error;
use params::Request::*;
use stilra_color::ColorDescription;
use wayland_protocols::wp::color_management::v1::server::wp_color_manager_v1::{
    Primaries as P, TransferFunction as T,
};
use wayland_protocols::wp::color_management::v1::server::wp_image_description_creator_params_v1 as params;
use wayland_server::WEnum;
use wm_surface_proto::color_management::creator::Params;

fn run(requests: Vec<params::Request>) -> Result<ColorDescription, Error> {
    let mut p = Params::default();

    for r in requests {
        p.update(r)?;
    }

    p.description()
}

fn named(transfer: T, primaries: P) -> Vec<params::Request> {
    vec![
        SetTfNamed {
            tf: WEnum::Value(transfer),
        },
        SetPrimariesNamed {
            primaries: WEnum::Value(primaries),
        },
    ]
}

#[stilra_unit::test]
fn mpv_sdr_requests_are_accepted() {
    let mut r = named(T::Gamma22, P::Srgb);
    r.push(SetLuminances {
        min_lum: 2000,
        max_lum: 80,
        reference_lum: 203,
    });
    assert!(run(r).is_ok());
}

#[stilra_unit::test]
fn mpv_hdr10_requests_are_accepted() {
    let mut r = named(T::St2084Pq, P::Bt2020);
    r.extend([
        SetMasteringLuminance {
            min_lum: 50,
            max_lum: 1000,
        },
        SetMaxCll { max_cll: 1000 },
        SetMaxFall { max_fall: 400 },
    ]);
    assert!(run(r).is_ok());
}

#[stilra_unit::test]
fn mpv_hlg_requests_are_accepted() {
    let mut r = named(T::Hlg, P::Bt2020);
    r.extend([SetMaxCll { max_cll: 1000 }, SetMaxFall { max_fall: 400 }]);
    assert!(run(r).is_ok());
}

/// Light levels outside the mastering range are no error: version 2+ clients are
/// exempt, and mpv sends them on this version 1 global with no or narrower
/// mastering metadata.
#[stilra_unit::test]
fn light_levels_outside_the_mastering_range_are_accepted() {
    let mut above = named(T::St2084Pq, P::Bt2020);
    above.extend([
        SetMasteringLuminance {
            min_lum: 50,
            max_lum: 1000,
        },
        SetMaxCll { max_cll: 1200 },
        SetMaxFall { max_fall: 400 },
    ]);
    assert!(run(above).is_ok(), "max_cll above mastering max");

    let mut unmastered = named(T::Gamma22, P::Srgb);
    unmastered.extend([SetMaxCll { max_cll: 1000 }, SetMaxFall { max_fall: 400 }]);
    assert!(run(unmastered).is_ok(), "light levels without mastering");

    let mut zero = named(T::St2084Pq, P::Bt2020);
    zero.extend([SetMaxCll { max_cll: 0 }, SetMaxFall { max_fall: 0 }]);
    assert!(run(zero).is_ok(), "zero means unknown");
}

#[stilra_unit::test]
fn invalid_luminance_is_still_rejected() {
    let lum = |min_lum, max_lum, reference_lum| SetLuminances {
        min_lum,
        max_lum,
        reference_lum,
    };

    let mut p = Params::default();
    assert_eq!(p.update(lum(2000, 0, 203)), Err(Error::InvalidLuminance));
    assert_eq!(p.update(lum(2000, 80, 0)), Err(Error::InvalidLuminance));
    // A real minimum of 80 cd/m2 equals max 80.
    assert_eq!(
        p.update(lum(800_000, 80, 203)),
        Err(Error::InvalidLuminance)
    );
    assert_eq!(
        p.update(SetMasteringLuminance {
            min_lum: 10000,
            max_lum: 1
        }),
        Err(Error::InvalidLuminance)
    );

    let mut r = named(T::St2084Pq, P::Bt2020);
    r.extend([SetMaxCll { max_cll: 400 }, SetMaxFall { max_fall: 1000 }]);
    assert_eq!(run(r).err(), Some(Error::InvalidLuminance), "fall > cll");
}
