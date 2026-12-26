//! Encodings of the compositor records, frames and input events.

use super::{Reader, Wire, Writer, invalid};
use crate::{
    AnimationState, Codes, Frame, Input, LayerInfo, LockRecovery, Options, Sample, WindowInfo,
};
use std::io;

/// Field-by-field encodings of plain structs.
macro_rules! record {
    ($($type:ident { $($field:ident),* })*) => {$(
        impl Wire for $type {
            fn put(&self, out: &mut Writer) {
                $(self.$field.put(out);)*
            }

            fn get(input: &mut Reader<'_>) -> io::Result<Self> {
                Ok(Self { $($field: Wire::get(input)?),* })
            }
        }
    )*};
}

record! {
    Options { size, refresh, config, outputs }
    WindowInfo { id, app_id, title, rect, content, drawn, opacity, floating, workspace }
    AnimationState { tracks, running, settled }
    LayerInfo { id, namespace, rect }
    LockRecovery { program, args, env, env_remove, stdout, stderr }
    Sample { name, args }
}

impl Wire for Codes {
    fn put(&self, out: &mut Writer) {
        self.width.put(out);
        self.height.put(out);
        self.maxval.put(out);
        self.rgb.put(out);
    }
    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        let codes = Self {
            width: Wire::get(input)?,
            height: Wire::get(input)?,
            maxval: Wire::get(input)?,
            rgb: Wire::get(input)?,
        };
        if codes.width.checked_mul(codes.height) != Some(codes.rgb.len()) {
            return Err(invalid("RGB dimensions"));
        }
        Ok(codes)
    }
}

/// Pixels go as one block, not byte by byte.
impl Wire for Frame {
    fn put(&self, out: &mut Writer) {
        self.width.put(out);
        self.height.put(out);
        out.bytes(&self.bgra);
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        let width = usize::get(input)?;
        let height = usize::get(input)?;
        let bytes = input.bytes()?;
        if width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(bytes.len()) {
            return Err(invalid("BGRA dimensions"));
        }

        Ok(Self {
            width,
            height,
            bgra: bytes.to_vec(),
        })
    }
}

impl Wire for Input {
    fn put(&self, out: &mut Writer) {
        match *self {
            Self::Key { code, down } => {
                out.u8(0);
                (code, down).put(out);
            }
            Self::PointerTo { x, y } => {
                out.u8(1);
                (x, y).put(out);
            }
            Self::Button { code, down } => {
                out.u8(2);
                (code, down).put(out);
            }
            Self::Wheel { notches } => {
                out.u8(3);
                notches.put(out);
            }
            Self::TouchDown { slot, x, y } => {
                out.u8(4);
                (slot, (x, y)).put(out);
            }
            Self::TouchMotion { slot, x, y } => {
                out.u8(5);
                (slot, (x, y)).put(out);
            }
            Self::TouchUp { slot } => {
                out.u8(6);
                slot.put(out);
            }
        }
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        let tag = input.u8()?;
        let get = |input: &mut Reader<'_>| -> io::Result<(u32, (f64, f64))> { Wire::get(input) };

        Ok(match tag {
            0 => {
                let (code, down) = Wire::get(input)?;
                Self::Key { code, down }
            }
            1 => {
                let (x, y) = Wire::get(input)?;
                Self::PointerTo { x, y }
            }
            2 => {
                let (code, down) = Wire::get(input)?;
                Self::Button { code, down }
            }
            3 => Self::Wheel {
                notches: Wire::get(input)?,
            },
            4 => {
                let (slot, (x, y)) = get(input)?;
                Self::TouchDown { slot, x, y }
            }
            5 => {
                let (slot, (x, y)) = get(input)?;
                Self::TouchMotion { slot, x, y }
            }
            6 => Self::TouchUp {
                slot: Wire::get(input)?,
            },
            _ => return Err(invalid("input")),
        })
    }
}
