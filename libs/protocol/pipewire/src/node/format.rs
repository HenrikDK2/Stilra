//! Format negotiation and two-step DmaBuf modifier fixation, as
//! xdg-desktop-portal-wlr and `pw_stream` producers do it: a Format with
//! an open (`DONT_FIXATE`) modifier makes the producer pick one and
//! re-announce EnumFormat with it first; the consumer then sends the
//! final, fixed Format.

use super::config::{Settings, VideoFormat};
use super::event::NegotiatedFormat;
use super::params::FormatState;
use super::send::errno;
use super::{ClientNode, Event, Outbox};
#[cfg(feature = "node-link")]
use crate::pod::Rectangle;
use crate::pod::ids::{format, media_subtype, media_type, param, prop_flag};
use crate::pod::{ChoiceKind, Fraction, Object, Pod, Type};
use crate::{Error, Result};

/// The modifier prop of a Format.
enum ModifierOffer {
    /// No modifier: MemFd.
    Absent,
    Fixed(u64),
    /// Open choice; the best modifier both sides support, if any.
    Open(Option<u64>),
}

impl ClientNode {
    /// PortSetParam(Format): set, fixate or (`None`) clear the format.
    pub(super) fn on_port_format(
        &mut self,
        param: Option<Object<'_>>,
        seq: u32,
        outbox: &mut Outbox,
    ) -> Result<()> {
        let Some(object) = param else {
            self.clear_format();
            return self.announce(outbox);
        };

        let Ok((offered, modifier)) = parse_format(&object, &self.settings) else {
            return self.refuse(outbox, seq, errno::EINVAL, "unsupported format");
        };

        // A new format invalidates the graph buffers (remote-node.c).
        self.clear_buffers();

        match modifier {
            ModifierOffer::Open(Some(modifier)) => {
                let chosen = NegotiatedFormat {
                    modifier: Some(modifier),
                    ..offered
                };

                // The daemon renegotiates on the EnumFormat flip, also
                // when the same modifier was fixated before.
                self.format = FormatState::Fixating(chosen);
                self.fixated = Some(chosen);
                self.param_serials.invalidate(param::ENUM_FORMAT);
                self.emit(Event::ModifierChosen {
                    format: chosen.format,
                    size: chosen.size,
                    modifier,
                });
            }
            ModifierOffer::Open(None) => {
                return self.refuse(outbox, seq, errno::EINVAL, "no common modifier");
            }
            ModifierOffer::Fixed(modifier) => self.set_negotiated(NegotiatedFormat {
                modifier: Some(modifier),
                ..offered
            }),
            ModifierOffer::Absent => self.set_negotiated(offered),
        }

        self.announce(outbox)
    }

    /// Drops the DmaBuf modifier of the current (fixating or negotiated)
    /// format because buffers with it cannot be allocated or used, and
    /// re-announces the remaining formats. Without modifiers left only
    /// the MemFd pod remains.
    pub fn modifier_failed(&mut self, outbox: &mut Outbox) -> Result<()> {
        self.require_node()?;

        let current = match self.format {
            FormatState::Fixating(format) | FormatState::Negotiated(format) => format.modifier,
            FormatState::Unnegotiated => None,
        };

        let modifier = current.ok_or(Error::State("no DmaBuf modifier in use"))?;
        self.settings.modifiers.retain(|kept| *kept != modifier);
        self.fixated = None;
        self.clear_format();

        self.announce(outbox)
    }

    /// Replaces the video offer. The current format stays until the daemon
    /// renegotiates.
    #[cfg(feature = "node-link")]
    pub(crate) fn set_video_offer(
        &mut self,
        stream_size: Rectangle,
        max_size: Rectangle,
        formats: &[VideoFormat],
        modifiers: &[u64],
        outbox: &mut Outbox,
    ) -> Result<()> {
        self.require_node()?;
        self.settings
            .set_video_offer(stream_size, max_size, formats, modifiers)?;
        self.fixated = None;

        self.announce(outbox)
    }

    fn set_negotiated(&mut self, negotiated: NegotiatedFormat) {
        self.format = FormatState::Negotiated(negotiated);
        self.emit(Event::FormatNegotiated(negotiated));
    }

    /// Back to unnegotiated; graph buffers go with the format.
    pub(super) fn clear_format(&mut self) {
        self.clear_buffers();

        if self.format != FormatState::Unnegotiated {
            self.format = FormatState::Unnegotiated;
            self.emit(Event::FormatCleared);
        }
    }
}

/// Reads a Format object; fails for anything this node did not offer.
fn parse_format(
    object: &Object<'_>,
    settings: &Settings,
) -> Result<(NegotiatedFormat, ModifierOffer)> {
    let media = fixed_prop(object, format::MEDIA_TYPE)?.as_id()?;
    let subtype = fixed_prop(object, format::MEDIA_SUBTYPE)?.as_id()?;

    if media != media_type::VIDEO || subtype != media_subtype::RAW {
        return Err(Error::Malformed("not raw video"));
    }

    let spa_format = fixed_prop(object, format::VIDEO_FORMAT)?.as_id()?;
    let video_format = VideoFormat::from_spa_id(spa_format)
        .filter(|candidate| settings.formats.contains(candidate))
        .ok_or(Error::Malformed("format not offered"))?;

    if video_format == VideoFormat::Xrgb2101010Pq {
        if object.find(format::VIDEO_MODIFIER).is_some() {
            return Err(Error::Malformed("PQ requires MemFd"));
        }

        for (key, value) in crate::pod::ids::PQ_COLORIMETRY {
            if let Some(prop) = object.find(key)
                && prop.value.as_id()? != value
            {
                return Err(Error::Malformed("unsupported PQ colorimetry"));
            }
        }
    }

    let size = fixed_prop(object, format::VIDEO_SIZE)?.as_rectangle()?;
    let max = settings.max_size;

    if size.width == 0 || size.height == 0 || size.width > max.width || size.height > max.height {
        return Err(Error::Malformed("size out of range"));
    }

    let framerate = optional_fraction(object, format::VIDEO_FRAMERATE)?
        .unwrap_or(Fraction { num: 0, denom: 1 });
    let max_framerate =
        optional_fraction(object, format::VIDEO_MAX_FRAMERATE)?.unwrap_or(Fraction {
            num: settings.max_framerate,
            denom: 1,
        });

    let negotiated = NegotiatedFormat {
        format: video_format,
        size,
        framerate,
        max_framerate,
        modifier: None,
    };

    Ok((negotiated, parse_modifier(object, &settings.modifiers)?))
}

fn parse_modifier(object: &Object<'_>, offered: &[u64]) -> Result<ModifierOffer> {
    let Some(prop) = object.find(format::VIDEO_MODIFIER) else {
        return Ok(ModifierOffer::Absent);
    };

    if offered.is_empty() {
        return Err(Error::Malformed("modifier without DmaBuf"));
    }

    if prop.flags & prop_flag::DONT_FIXATE != 0 {
        let chosen = choose_modifier(prop.value, offered)?;

        return Ok(ModifierOffer::Open(chosen));
    }

    let modifier = fixed_value(prop.value)?.as_long()? as u64;

    if !offered.contains(&modifier) {
        return Err(Error::Malformed("modifier not offered"));
    }

    Ok(ModifierOffer::Fixed(modifier))
}

/// First modifier of `offered` (preference order) the consumer's
/// modifier pod (plain Long or choice of Longs) contains.
fn choose_modifier(value: Pod<'_>, offered: &[u64]) -> Result<Option<u64>> {
    for modifier in offered {
        if contains_modifier(value, *modifier)? {
            return Ok(Some(*modifier));
        }
    }

    Ok(None)
}

fn contains_modifier(value: Pod<'_>, modifier: u64) -> Result<bool> {
    if value.pod_type() != Type::Choice {
        return Ok(value.as_long()? as u64 == modifier);
    }

    for element in value.as_choice()?.values() {
        if element.as_long()? as u64 == modifier {
            return Ok(true);
        }
    }

    Ok(false)
}

/// A prop's value that must be fixed: a plain pod or a None choice.
fn fixed_prop<'a>(object: &Object<'a>, key: u32) -> Result<Pod<'a>> {
    let prop = object
        .find(key)
        .ok_or(Error::Malformed("format prop missing"))?;

    fixed_value(prop.value)
}

fn optional_fraction(object: &Object<'_>, key: u32) -> Result<Option<Fraction>> {
    let Some(prop) = object.find(key) else {
        return Ok(None);
    };

    fixed_value(prop.value)?.as_fraction().map(Some)
}

/// Plain pod, or the default of a None choice (`spa_pod_fixate` output).
fn fixed_value(value: Pod<'_>) -> Result<Pod<'_>> {
    if value.pod_type() != Type::Choice {
        return Ok(value);
    }

    let choice = value.as_choice()?;

    if choice.kind() != ChoiceKind::None {
        return Err(Error::Malformed("format value not fixed"));
    }

    choice
        .values()
        .next()
        .ok_or(Error::Malformed("empty choice"))
}
