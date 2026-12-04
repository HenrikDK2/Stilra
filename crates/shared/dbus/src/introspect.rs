use crate::{
    ObjectServer, Type,
    server::{INTRO, PROPS},
};

use std::{collections::BTreeSet, fmt::Write};
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn method(xml: &mut String, name: &str, input: &str, output: &str) {
    write!(xml, "<method name=\"{}\">", escape(name)).unwrap();
    for (sig, direction) in [(input, "in"), (output, "out")] {
        for arg_type in Type::parse(sig).unwrap() {
            write!(
                xml,
                "<arg type=\"{}\" direction=\"{direction}\"/>",
                arg_type.signature()
            )
            .unwrap()
        }
    }
    xml.push_str("</method>")
}

impl ObjectServer {
    pub(crate) fn xml(&self, path: &str) -> Option<String> {
        let prefix = format!("{}/", path.trim_end_matches('/'));
        let children: BTreeSet<_> = self
            .objects
            .keys()
            .filter_map(|p| {
                p.strip_prefix(&prefix)?
                    .split('/')
                    .next()
                    .filter(|text| !text.is_empty())
            })
            .collect();
        let interfaces = self.objects.get(path);
        if children.is_empty() && interfaces.is_none() {
            return None;
        }
        let mut xml = format!("<node><interface name=\"{INTRO}\">");
        method(&mut xml, "Introspect", "", "s");
        xml.push_str("</interface>");
        if let Some(interfaces) = interfaces {
            write!(xml, "<interface name=\"{PROPS}\">").unwrap();
            for (name, input, output) in [
                ("Get", "ss", "v"),
                ("GetAll", "s", "a{sv}"),
                ("Set", "ssv", ""),
            ] {
                method(&mut xml, name, input, output)
            }
            xml.push_str("<signal name=\"PropertiesChanged\"><arg type=\"s\"/><arg type=\"a{sv}\"/><arg type=\"as\"/></signal></interface>");
            for (name, interface) in interfaces {
                write!(xml, "<interface name=\"{}\">", escape(name)).unwrap();
                for (name, method_spec) in &interface.methods {
                    method(&mut xml, name, &method_spec.input, &method_spec.output)
                }
                for (name, (value, writable)) in &interface.properties {
                    write!(
                        xml,
                        "<property name=\"{}\" type=\"{}\" access=\"{}\"/>",
                        escape(name),
                        escape(&value.ty().signature()),
                        if *writable { "readwrite" } else { "read" }
                    )
                    .unwrap()
                }
                xml.push_str("</interface>")
            }
        }
        for child in children {
            write!(xml, "<node name=\"{}\"/>", escape(child)).unwrap()
        }
        xml.push_str("</node>");
        Some(xml)
    }
}
