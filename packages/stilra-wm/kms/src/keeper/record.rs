//! No property names, arbitrary values or metadata blobs can be supplied.
//! Rollback always restores untagged SDR (`max bpc` only); an already-HDR
//! connector is eligible only when this session drives HDR on it.
use super::{HOLD, invalid};
use crate::Plan;
use std::{
    fs::File,
    io,
    os::{
        fd::AsFd,
        unix::fs::{FileTypeExt, MetadataExt},
    },
};
use stilra_sys_display::drm;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Original {
    pub card: u8,
    connector: u32,
    crtc: u32,
    blob: u32,
    space: u8,
    bpc: u8,
    saved: u8,
}

impl Original {
    pub const SIZE: usize = 16;

    pub fn bytes(self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        bytes[..4].copy_from_slice(&[self.card, self.space, self.bpc, self.saved]);
        bytes[4..8].copy_from_slice(&self.connector.to_le_bytes());
        bytes[8..12].copy_from_slice(&self.crtc.to_le_bytes());
        bytes[12..].copy_from_slice(&self.blob.to_le_bytes());
        bytes
    }

    pub fn parse(bytes: [u8; Self::SIZE]) -> io::Result<Self> {
        let value = Self {
            card: bytes[0],
            space: bytes[1],
            bpc: bytes[2],
            saved: bytes[3],
            connector: u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
            crtc: u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
            blob: u32::from_le_bytes(bytes[12..].try_into().unwrap()),
        };
        if value.card >= 64
            || value.connector == 0
            || value.crtc == 0
            || value.space > 15
            || ((value.bpc, value.saved) != (0, 0)
                && (!(6..=16).contains(&value.bpc) || !(6..=16).contains(&value.saved)))
        {
            return Err(invalid());
        }
        Ok(value)
    }

    pub fn fresh(bytes: &[u8], now: u64) -> io::Result<Self> {
        let (time, data) = bytes.split_at_checked(8).ok_or_else(invalid)?;
        let age = now
            .checked_sub(u64::from_le_bytes(time.try_into().unwrap()))
            .ok_or_else(invalid)?;
        if age >= HOLD.as_nanos() as u64 {
            return Err(invalid());
        }
        Self::parse(data.try_into().map_err(|_| invalid())?)
    }

    fn live(plan: &Plan, saved: u8) -> io::Result<Self> {
        let stat = File::from(plan.card.as_fd().try_clone_to_owned()?).metadata()?;
        let minor = stat.rdev().checked_sub(226 << 8).ok_or_else(invalid)?;
        if !stat.file_type().is_char_device() || minor >= 64 {
            return Err(invalid());
        }
        let props = plan.card.properties(plan.connector, drm::CONNECTOR)?;
        Self::from_properties(minor as u8, plan.connector, plan.crtc, saved, &props)
    }

    pub(super) fn from_properties(
        card: u8,
        connector: u32,
        crtc: u32,
        saved: u8,
        props: &drm::Properties,
    ) -> io::Result<Self> {
        // Some connectors have no max-bpc property. Zero is reserved for absence.
        let restorable = match props.get(drm::MAX_BPC) {
            None => saved == 0,
            Some(prop) => {
                saved != 0
                    && matches!(prop.values.as_slice(), [lo, hi] if (*lo..=*hi).contains(&u64::from(saved)))
            }
        };
        if !restorable {
            return Err(invalid());
        }
        if props.get("CRTC_ID").map(|v| v.value) != Some(u64::from(crtc)) {
            return Err(invalid());
        }
        let property = |key: &str| props.get(key).map_or(0, |p| p.value);
        let value = Self {
            card,
            connector,
            crtc,
            blob: property(drm::HDR_OUTPUT_METADATA)
                .try_into()
                .map_err(|_| invalid())?,
            space: property(drm::COLORSPACE)
                .try_into()
                .map_err(|_| invalid())?,
            bpc: property(drm::MAX_BPC).try_into().map_err(|_| invalid())?,
            saved,
        };
        Self::parse(value.bytes())
    }

    pub fn capture(plan: &Plan) -> io::Result<Self> {
        let saved = Self::saved_bpc(&plan.color, plan.previous_metadata.is_some())?;
        Self::live(plan, saved)
    }

    pub(super) fn saved_bpc(
        color: &crate::plan::hdr::ConnectorPlan,
        had_metadata: bool,
    ) -> io::Result<u8> {
        let already_tagged = had_metadata
            || color
                .settings
                .iter()
                .any(|p| p.key != drm::MAX_BPC && p.previous != 0);
        if already_tagged && color.hdr.is_none() {
            return Err(invalid());
        }

        let saved = color
            .settings
            .iter()
            .find(|p| p.key == drm::MAX_BPC)
            .map_or(0, |p| if already_tagged { p.sdr } else { p.previous });
        saved.try_into().map_err(|_| invalid())
    }

    pub fn apply(self, plan: &mut Plan) -> io::Result<()> {
        let live = Self::live(plan, self.saved)?;
        self.apply_if_live(live, &mut plan.color, &mut plan.previous_metadata)
    }

    pub(super) fn apply_if_live(
        self,
        live: Self,
        color: &mut crate::plan::hdr::ConnectorPlan,
        previous_metadata: &mut Option<Vec<u8>>,
    ) -> io::Result<()> {
        if self != live {
            return Err(invalid());
        }

        for setting in &mut color.settings {
            setting.previous = if setting.key == drm::MAX_BPC {
                u64::from(self.saved)
            } else {
                0
            };
        }

        *previous_metadata = None;
        Ok(())
    }
}
