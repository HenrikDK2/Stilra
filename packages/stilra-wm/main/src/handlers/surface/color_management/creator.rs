use super::*;
use params::Error;
use stilra_color::{Luminance, MasteringDisplay};

#[derive(Default)]
pub(super) struct Params {
    tf: Option<Transfer>,
    primaries: Option<Primaries>,
    luminances: Option<(u32, u32, u32)>,
    mastering: Option<Primaries>,
    target: Option<(u32, u32)>,
    cll: Option<u32>,
    fall: Option<u32>,
}

unbound!(std::sync::Mutex<Params>);

fn set<T>(slot: &mut Option<T>, value: T) -> Result<(), Error> {
    if slot.is_some() {
        Err(Error::AlreadySet)
    } else {
        *slot = Some(value);
        Ok(())
    }
}

fn above_min(value: u32, min: u32) -> bool {
    u64::from(value) * 10000 > u64::from(min)
}

impl Params {
    fn description(&self) -> Result<ColorDescription, Error> {
        let transfer = self.tf.ok_or(Error::IncompleteSet)?;
        let primaries = self.primaries.ok_or(Error::IncompleteSet)?;
        let (min, max, reference) = self.luminances.unwrap_or(match transfer {
            Transfer::Pq => (50, 10000, 203),
            Transfer::Hlg => (50, 1000, 203),
            _ => (2000, 80, 80),
        });
        let min = min as f64 / 10000.;

        let max = if transfer == Transfer::Pq && self.luminances.is_some() {
            min + 10000.
        } else {
            f64::from(max)
        };
        let (black, peak) = self
            .target
            .map_or((min, max), |(a, b)| (f64::from(a) / 10000., f64::from(b)));
        // Version 1 also requires both light levels inside the mastering range; version 2
        // dropped that, mpv/libplacebo send out-of-range or unmastered values on this
        // version 1 global and die on the error, so only max_fall <= max_cll is enforced.
        if matches!((self.fall, self.cll), (Some(f), Some(c)) if f > c) {
            return Err(Error::InvalidLuminance);
        }

        Ok(ColorDescription {
            primaries,
            transfer,
            luminance: Luminance {
                min: min as f32,
                max: max as f32,
                reference_white: reference as f32,
                max_cll: self.cll.map(|n| n as f32),
                max_fall: self.fall.map(|n| n as f32),
            },
            mastering: (self.target.is_some() || self.mastering.is_some()).then_some(
                MasteringDisplay {
                    primaries: self.mastering.unwrap_or(primaries),
                    min: black as f32,
                    max: peak as f32,
                },
            ),
        })
    }

    fn update(&mut self, req: params::Request) -> Result<(), Error> {
        use params::Request::*;

        match req {
            SetTfNamed { tf } => set(
                &mut self.tf,
                description::TRANSFERS
                    .iter()
                    .find(|(t, _)| WEnum::Value(*t) == tf)
                    .ok_or(Error::InvalidTf)?
                    .1,
            ),
            SetPrimariesNamed { primaries } => set(
                &mut self.primaries,
                crate::commit::color::PRIMARIES
                    .iter()
                    .find(|(p, _)| WEnum::Value(*p) == primaries)
                    .ok_or(Error::InvalidPrimariesNamed)?
                    .1,
            ),
            SetLuminances {
                min_lum,
                max_lum,
                reference_lum,
            } => {
                if !above_min(max_lum, min_lum) || !above_min(reference_lum, min_lum) {
                    return Err(Error::InvalidLuminance);
                }

                set(&mut self.luminances, (min_lum, max_lum, reference_lum))
            }
            SetMasteringLuminance { min_lum, max_lum } => {
                if !above_min(max_lum, min_lum) {
                    return Err(Error::InvalidLuminance);
                }

                set(&mut self.target, (min_lum, max_lum))
            }
            SetMasteringDisplayPrimaries {
                r_x,
                r_y,
                g_x,
                g_y,
                b_x,
                b_y,
                w_x,
                w_y,
            } => set(
                &mut self.mastering,
                Primaries::Custom(
                    [[r_x, r_y], [g_x, g_y], [b_x, b_y], [w_x, w_y]]
                        .map(|xy| xy.map(|n| n as f32 / 1e6)),
                ),
            ),
            SetMaxCll { max_cll } => set(&mut self.cll, max_cll),
            SetMaxFall { max_fall } => set(&mut self.fall, max_fall),
            _ => Err(Error::UnsupportedFeature),
        }
    }
}
requests!(
    params::WpImageDescriptionCreatorParamsV1,
    Data<Mutex<Params>>,
    |s, obj, req, data, init| {
        let mut p = data.lock().unwrap();

        let result = if let params::Request::Create { image_description } = req {
            p.description().map(|color| {
                Image {
                    color,
                    id: s.displays.color.next_id(),
                    information: false,
                }
                .ready(image_description, init)
            })
        } else {
            p.update(req)
        };

        if let Err(error) = result {
            obj.post_error(error, format!("{error:?}"));
        }
    }
);

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use params::Request::*;
    use wayland_protocols::wp::color_management::v1::server::wp_color_manager_v1::{
        Primaries as P, TransferFunction as T,
    };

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
}
