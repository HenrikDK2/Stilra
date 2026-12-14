use crate::{Connection, Kind, Message, Value, server::PROPS};
use std::io;

#[cfg(test)]
mod tests;

/// An interface at a fixed path or at a path supplied by discovery.
///
/// ```text
/// use stilra_dbus::Proxy;
/// let device = Proxy::new("/device", "org.example.Device");
/// let request = device.get_all(":1.2");
/// assert_eq!(request.member.as_deref(), Some("GetAll"));
/// ```
#[derive(Clone, Copy)]
pub struct Proxy<'a> {
    path: &'a str,
    interface: &'a str,
}

impl<'a> Proxy<'a> {
    pub const fn new(path: &'a str, interface: &'a str) -> Self {
        Self { path, interface }
    }

    pub fn call(self, owner: &str, member: &str, body: Vec<Value>) -> Message {
        Message::call(owner, self.path, self.interface, member, body)
    }

    pub fn get_all(self, owner: &str) -> Message {
        Message::call(
            owner,
            self.path,
            PROPS,
            "GetAll",
            vec![Value::String(self.interface.into())],
        )
    }

    pub fn get(self, owner: &str, property: &str) -> Message {
        Message::call(
            owner,
            self.path,
            PROPS,
            "Get",
            vec![
                Value::String(self.interface.into()),
                Value::String(property.into()),
            ],
        )
    }

    pub fn set(self, owner: &str, property: &str, value: Value) -> Message {
        Message::call(
            owner,
            self.path,
            PROPS,
            "Set",
            vec![
                Value::String(self.interface.into()),
                Value::String(property.into()),
                Value::Variant(Box::new(value)),
            ],
        )
    }

    pub fn watch_signal(
        self,
        bus: &mut Connection,
        member: &str,
        sender: Option<&str>,
    ) -> io::Result<()> {
        bus.send(self.signal_match(Some(member), sender)?).map(drop)
    }

    pub fn watch_properties(self, bus: &mut Connection) -> io::Result<()> {
        let props = Self::new(self.path, PROPS);
        bus.send(props.match_request(Some("PropertiesChanged"), None, Some(self.interface))?)
            .map(drop)
    }

    /// Build a subscription request for callers that wait for its acknowledgement.
    pub fn signal_match(self, member: Option<&str>, sender: Option<&str>) -> io::Result<Message> {
        self.match_request(member, sender, None)
    }

    fn match_request(
        self,
        member: Option<&str>,
        sender: Option<&str>,
        arg0: Option<&str>,
    ) -> io::Result<Message> {
        let fields = [
            ("interface", Some(self.interface)),
            ("member", member),
            ("path", Some(self.path).filter(|path| !path.is_empty())),
            ("sender", sender),
            ("arg0", arg0),
        ];
        let prefix = "type='signal'";
        let capacity = prefix.len()
            + fields
                .iter()
                .filter_map(|(key, value)| value.map(|value| key.len() + value.len() + 4))
                .sum::<usize>();
        let mut rule = String::with_capacity(capacity);
        rule.push_str(prefix);

        for (key, value) in fields {
            if let Some(value) = value {
                if value.contains('\'') {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "invalid match field",
                    ));
                }

                rule.push(',');
                rule.push_str(key);
                rule.push_str("='");
                rule.push_str(value);
                rule.push('\'');
            }
        }
        Ok(Message::bus("AddMatch", vec![Value::String(rule)]))
    }

    pub fn signal<'m>(self, message: &'m Message, member: &str) -> Option<&'m [Value]> {
        self.signal_body(message, self.interface, member)
    }

    pub fn property_change(self, message: &Message) -> Option<(&Value, &[Value])> {
        match self.signal_body(message, PROPS, "PropertiesChanged")? {
            [
                Value::String(interface),
                props,
                Value::Array(_, invalidated),
            ] if interface == self.interface => Some((props, invalidated)),

            _ => None,
        }
    }

    fn signal_body<'m>(
        self,
        message: &'m Message,
        interface: &str,
        member: &str,
    ) -> Option<&'m [Value]> {
        (message.kind == Kind::Signal
            && (self.path.is_empty() || message.path.as_deref() == Some(self.path))
            && message.interface.as_deref() == Some(interface)
            && message.member.as_deref() == Some(member))
        .then_some(message.body.as_slice())
    }
}

/// Declare typed fields read from an interface's cached properties.
///
/// ```text
/// use stilra_dbus::{proxy_properties, object_manager::Properties};
/// proxy_properties! {
///     struct BatteryFields {
///         percent: f64 = "Percentage" => Double,
///     }
/// }
/// assert_eq!(BatteryFields::read(&Properties::default()).percent, None);
/// ```
#[macro_export]
macro_rules! proxy_properties {
    (struct $name:ident<$lt:lifetime> {
        $($field:ident: $ty:ty = $property:literal => $variant:ident,)*
    }) => {
        struct $name<$lt> {
            $($field: Option<$ty>,)*
        }

        impl<$lt> $name<$lt> {
            fn read_fields(mut get: impl FnMut(&str) -> Option<&$lt $crate::Value>) -> Self {
                Self {
                    $($field: $crate::proxy_properties!(@field get($property), $variant),)*
                }
            }
        }
    };
    (struct $name:ident { $($field:ident: $ty:ty = $property:literal => $variant:ident,)* }) => {
        struct $name {
            $($field: Option<$ty>,)*
        }

        impl $name {
            fn read(properties: &$crate::object_manager::Properties) -> Self {
                Self {
                    $($field: $crate::proxy_properties!(
                        @field properties.get($property), $variant
                    ),)*
                }
            }
        }
    };
    (@field $value:expr, Array) => {
        match $value {
            Some($crate::Value::Array(_, values)) => Some(values.as_slice()),
            _ => None,
        }
    };
    (@field $value:expr, Text) => {
        match $value {
            Some($crate::Value::String(text) | $crate::Value::Path(text)) => Some(text.as_str()),
            _ => None,
        }
    };
    (@field $value:expr, String) => {
        match $value {
            Some($crate::Value::String(text)) => Some(text.as_str()),
            _ => None,
        }
    };
    (@field $value:expr, Path) => {
        match $value {
            Some($crate::Value::Path(path)) => Some(path.as_str()),
            _ => None,
        }
    };
    (@field $value:expr, Value) => { $value };
    (@field $value:expr, $variant:ident) => {
        match $value {
            Some($crate::Value::$variant(value)) => Some(*value),
            _ => None,
        }
    };
}
