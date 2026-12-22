//! Introspection XML for `org.freedesktop.DBus.Introspectable.Introspect`.

use crate::{
    ObjectServer, Type,
    server::{INTRO, Interface, PROPS},
};

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

/// Name and argument signatures of one introspected method.
struct MethodSignature {
    name: &'static str,
    input: &'static str,
    output: &'static str,
}

/// Standard methods of `org.freedesktop.DBus.Properties`.
const PROPERTIES_METHODS: [MethodSignature; 3] = [
    MethodSignature {
        name: "Get",
        input: "ss",
        output: "v",
    },
    MethodSignature {
        name: "GetAll",
        input: "s",
        output: "a{sv}",
    },
    MethodSignature {
        name: "Set",
        input: "ssv",
        output: "",
    },
];

const PROPERTIES_CHANGED_SIGNAL: &str = concat!(
    "<signal name=\"PropertiesChanged\">",
    "<arg type=\"s\"/>",
    "<arg type=\"a{sv}\"/>",
    "<arg type=\"as\"/>",
    "</signal>",
);

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Signatures are validated on registration, so parsing cannot fail here.
fn write_method(xml: &mut String, name: &str, input: &str, output: &str) {
    write!(xml, "<method name=\"{}\">", escape(name)).unwrap();

    for (signature, direction) in [(input, "in"), (output, "out")] {
        for arg_type in Type::parse(signature).expect("signatures are validated on registration") {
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

fn write_properties_interface(xml: &mut String) {
    write!(xml, "<interface name=\"{PROPS}\">").unwrap();

    for method in PROPERTIES_METHODS {
        write_method(xml, method.name, method.input, method.output)
    }

    xml.push_str(PROPERTIES_CHANGED_SIGNAL);
    xml.push_str("</interface>");
}

fn write_interface(xml: &mut String, name: &str, interface: &Interface) {
    write!(xml, "<interface name=\"{}\">", escape(name)).unwrap();

    for (method_name, method) in &interface.methods {
        write_method(xml, method_name, &method.input, &method.output)
    }

    for (property_name, property) in &interface.properties {
        let access = if property.writable {
            "readwrite"
        } else {
            "read"
        };
        write!(
            xml,
            "<property name=\"{}\" type=\"{}\" access=\"{access}\"/>",
            escape(property_name),
            escape(&property.value.ty().signature()),
        )
        .unwrap()
    }

    xml.push_str("</interface>")
}

impl ObjectServer {
    /// First path element of every exported object below `path`.
    fn child_names(&self, path: &str) -> BTreeSet<&str> {
        let prefix = format!("{}/", path.trim_end_matches('/'));
        self.objects
            .keys()
            .filter_map(|object_path| {
                object_path
                    .strip_prefix(&prefix)?
                    .split('/')
                    .next()
                    .filter(|name| !name.is_empty())
            })
            .collect()
    }

    /// Introspection document for `path`, or `None` when nothing is exported
    /// at or below it.
    pub(crate) fn xml(&self, path: &str) -> Option<String> {
        let children = self.child_names(path);
        let interfaces: Option<&BTreeMap<String, Interface>> = self.objects.get(path);

        if children.is_empty() && interfaces.is_none() {
            return None;
        }

        let mut xml = format!("<node><interface name=\"{INTRO}\">");
        write_method(&mut xml, "Introspect", "", "s");
        xml.push_str("</interface>");

        if let Some(interfaces) = interfaces {
            write_properties_interface(&mut xml);

            for (name, interface) in interfaces {
                write_interface(&mut xml, name, interface)
            }
        }

        for child in children {
            write!(xml, "<node name=\"{}\"/>", escape(child)).unwrap()
        }

        xml.push_str("</node>");

        Some(xml)
    }
}
