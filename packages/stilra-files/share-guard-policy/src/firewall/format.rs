//! Backend-specific nftables and ipset script formatters.
use std::fmt::Write;
use stilra_samba_admin_api::network::format_mac;

use super::{Elements, TABLE};

#[inline]
fn push_fmt(out: &mut String, args: std::fmt::Arguments<'_>) {
    // Formatting into a `String` is infallible.
    let _ok = out.write_fmt(args).is_ok();
}

fn write_nft_set<T>(
    out: &mut String,
    name: &str,
    mut items: impl Iterator<Item = T>,
    mut write_item: impl FnMut(&mut String, T),
) {
    push_fmt(out, format_args!("flush set {TABLE} {name}\n"));
    let Some(first) = items.next() else {
        return;
    };

    push_fmt(out, format_args!("add element {TABLE} {name} {{ "));
    write_item(out, first);
    for item in items {
        out.push_str(", ");
        write_item(out, item);
    }

    out.push_str(" }\n");
}

fn write_nft_timeout(out: &mut String, secs: Option<u64>) {
    if let Some(secs) = secs {
        push_fmt(out, format_args!(" timeout {secs}s"));
    }
}

pub(super) fn write_nft_bans(out: &mut String, elements: &Elements<'_>) {
    write_nft_set(
        out,
        "stilra-ban4",
        elements.ban4.iter(),
        |buf, (ip, secs)| {
            push_fmt(buf, format_args!("{ip}"));
            write_nft_timeout(buf, *secs);
        },
    );
    write_nft_set(
        out,
        "stilra-ban6",
        elements.ban6.iter(),
        |buf, (ip, secs)| {
            push_fmt(buf, format_args!("{ip}"));
            write_nft_timeout(buf, *secs);
        },
    );
    write_nft_set(
        out,
        "stilra-banmac",
        elements.banmac.iter(),
        |buf, (mac, secs)| {
            buf.push_str(&format_mac(mac));
            write_nft_timeout(buf, *secs);
        },
    );
}

pub(super) fn write_nft_allows(out: &mut String, elements: &Elements<'_>) {
    write_nft_set(
        out,
        "stilra-allow4",
        elements.allow4.iter(),
        |buf, (iface, prefix)| {
            push_fmt(
                buf,
                format_args!("\"{iface}\" . {}/{}", prefix.address, prefix.length),
            );
        },
    );
    write_nft_set(
        out,
        "stilra-allow6",
        elements.allow6.iter(),
        |buf, (iface, prefix)| {
            push_fmt(
                buf,
                format_args!("\"{iface}\" . {}/{}", prefix.address, prefix.length),
            );
        },
    );
}

fn write_ipset_set<T>(
    out: &mut String,
    name: &str,
    kind: &str,
    items: impl Iterator<Item = T>,
    mut write_item: impl FnMut(&mut String, T),
) {
    push_fmt(
        out,
        format_args!("create {name}-next {kind} -exist\nflush {name}-next\n"),
    );
    for item in items {
        push_fmt(out, format_args!("add {name}-next "));
        write_item(out, item);
        out.push_str(" -exist\n");
    }

    push_fmt(
        out,
        format_args!("swap {name}-next {name}\ndestroy {name}-next\n"),
    );
}

fn write_ipset_timeout(out: &mut String, secs: Option<u64>) {
    let value = secs.unwrap_or(0);
    push_fmt(out, format_args!(" timeout {value}"));
}

pub(super) fn write_ipset_bans(out: &mut String, elements: &Elements<'_>) {
    write_ipset_set(
        out,
        "stilra-ban4",
        "hash:ip family inet timeout 0",
        elements.ban4.iter(),
        |buf, (ip, secs)| {
            push_fmt(buf, format_args!("{ip}"));
            write_ipset_timeout(buf, *secs);
        },
    );
    write_ipset_set(
        out,
        "stilra-ban6",
        "hash:ip family inet6 timeout 0",
        elements.ban6.iter(),
        |buf, (ip, secs)| {
            push_fmt(buf, format_args!("{ip}"));
            write_ipset_timeout(buf, *secs);
        },
    );
    write_ipset_set(
        out,
        "stilra-banmac",
        "hash:mac timeout 0",
        elements.banmac.iter(),
        |buf, (mac, secs)| {
            buf.push_str(&format_mac(mac));
            write_ipset_timeout(buf, *secs);
        },
    );
}

pub(super) fn write_ipset_allows(out: &mut String, elements: &Elements<'_>) {
    write_ipset_set(
        out,
        "stilra-allow4",
        "hash:net,iface family inet",
        elements.allow4.iter(),
        |buf, (iface, prefix)| {
            push_fmt(
                buf,
                format_args!("{}/{},{iface}", prefix.address, prefix.length),
            );
        },
    );
    write_ipset_set(
        out,
        "stilra-allow6",
        "hash:net,iface family inet6",
        elements.allow6.iter(),
        |buf, (iface, prefix)| {
            push_fmt(
                buf,
                format_args!("{}/{},{iface}", prefix.address, prefix.length),
            );
        },
    );
}
