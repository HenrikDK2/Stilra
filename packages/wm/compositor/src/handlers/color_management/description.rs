use super::*;
use manager::{Primaries as P, TransferFunction as T};

pub(super) const PRIMARIES: &[(P, Primaries)] = &[
    (P::Srgb, Primaries::Srgb),
    (P::Bt2020, Primaries::Bt2020),
    (P::DisplayP3, Primaries::DisplayP3),
];
pub(super) const TRANSFERS: &[(T, Transfer)] = &[
    (T::Gamma22, Transfer::Gamma22),
    (T::Srgb, Transfer::Srgb),
    (T::St2084Pq, Transfer::Pq),
    (T::Hlg, Transfer::Hlg),
    (T::ExtLinear, Transfer::Linear),
];
pub(super) struct Image {
    pub color: ColorDescription,
    pub id: u32,
    pub information: bool,
}

impl Image {
    pub fn ready(self, new: New<image::WpImageDescriptionV1>, init: &mut DataInit<'_, State>) {
        let id = self.id;
        init.init(new, self).ready(id);
    }
}

fn coordinates(p: Primaries) -> [i32; 8] {
    match p {
        Primaries::Srgb => [
            640000, 330000, 300000, 600000, 150000, 60000, 312700, 329000,
        ],
        Primaries::Bt2020 => [
            708000, 292000, 170000, 797000, 131000, 46000, 312700, 329000,
        ],
        Primaries::DisplayP3 => [
            680000, 320000, 265000, 690000, 150000, 60000, 312700, 329000,
        ],
        Primaries::Custom(xy) => std::array::from_fn(|i| (xy[i / 2][i % 2] * 1e6).round() as i32),
    }
}
requests!(
    image::WpImageDescriptionV1,
    Image,
    |s, obj, req, data, init| {
        if let image::Request::GetInformation { information } = req {
            let i = init.init(information, ());

            if !data.information {
                obj.post_error(image::Error::NoInformation, "client-created description");
                return;
            }

            let c = data.color;
            let [rx, ry, gx, gy, bx, by, wx, wy] = coordinates(c.primaries);
            i.primaries(rx, ry, gx, gy, bx, by, wx, wy);

            if let Some(&(p, _)) = PRIMARIES.iter().find(|(_, p)| *p == c.primaries) {
                i.primaries_named(p);
            }

            let tf = TRANSFERS.iter().find(|(_, t)| *t == c.transfer).unwrap().0;
            i.tf_named(tf);
            let l = c.luminance;
            let scaled = |min: f32| (min * 10000.).round() as u32;
            i.luminances(
                scaled(l.min),
                l.max.round() as u32,
                l.reference_white.round() as u32,
            );
            let m = c.mastering.unwrap_or(shared_color::MasteringDisplay {
                primaries: c.primaries,
                min: l.min,
                max: l.max,
            });
            let [rx, ry, gx, gy, bx, by, wx, wy] = coordinates(m.primaries);
            i.target_primaries(rx, ry, gx, gy, bx, by, wx, wy);
            i.target_luminance(scaled(m.min), m.max.round() as u32);

            if let Some(max) = l.max_cll {
                i.target_max_cll(max.round() as u32);
            }

            if let Some(max) = l.max_fall {
                i.target_max_fall(max.round() as u32);
            }

            s.color_protocol.pending_done.push(i);
        }
    }
);
requests!(info::WpImageDescriptionInfoV1);
