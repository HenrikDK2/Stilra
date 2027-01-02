use super::*;
use params::Error;
use stilra_color::{Luminance, MasteringDisplay};
use wayland_server::WEnum;

#[derive(Default)]
pub struct Params {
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
    /// The description these requests add up to.
    pub fn description(&self) -> Result<ColorDescription, Error> {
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

    /// Applies one creator request.
    pub fn update(&mut self, req: params::Request) -> Result<(), Error> {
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
                wm_commit::color::PRIMARIES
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
        let mut p = data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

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
