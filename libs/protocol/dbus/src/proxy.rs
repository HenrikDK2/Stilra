use crate::{Connection, Kind, Message, Value, object_manager::PROPS};
use std::io;

/// An interface at a fixed path or at a path supplied by discovery.
///
/// ```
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
        self.watch(bus, self.interface, member, sender, None)
    }

    pub fn watch_properties(self, bus: &mut Connection) -> io::Result<()> {
        self.watch(bus, PROPS, "PropertiesChanged", None, Some(self.interface))
    }

    fn watch(
        self,
        bus: &mut Connection,
        interface: &str,
        member: &str,
        sender: Option<&str>,
        arg0: Option<&str>,
    ) -> io::Result<()> {
        let mut rule = String::from("type='signal'");

        for (key, value) in [
            ("interface", Some(interface)),
            ("member", Some(member)),
            ("path", Some(self.path).filter(|path| !path.is_empty())),
            ("sender", sender),
            ("arg0", arg0),
        ] {
            if let Some(value) = value {
                if value.contains('\'') {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "invalid match field",
                    ));
                }

                rule.push_str(&format!(",{key}='{value}'"));
            }
        }
        bus.add_match(&rule).map(|_| ())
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
/// ```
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
    (struct $name:ident { $($field:ident: $ty:ty = $property:literal => $variant:ident,)* }) => {
        struct $name {
            $($field: Option<$ty>,)*
        }

        impl $name {
            fn read(properties: &$crate::object_manager::Properties) -> Self {
                Self {
                    $($field: match properties.get($property) {
                        Some($crate::Value::$variant(value)) => Some(*value),
                        _ => None,
                    },)*
                }
            }
        }
    };
}
