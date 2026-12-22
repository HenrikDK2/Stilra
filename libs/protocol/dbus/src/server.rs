use crate::{Kind, Message, Type, Value, message::signature, types::code};
use std::collections::BTreeMap;

pub(crate) const PROPS: &str = "org.freedesktop.DBus.Properties";
pub(crate) const INTRO: &str = "org.freedesktop.DBus.Introspectable";
const PEER: &str = "org.freedesktop.DBus.Peer";

/// Message flag: the caller does not want a method return or error.
const NO_REPLY_EXPECTED: u8 = 1;

pub struct MethodError {
    pub name: String,
    pub message: String,
}

/// Errors from the `org.freedesktop.DBus.Error` namespace that dispatch raises.
#[derive(Clone, Copy, Debug)]
enum StandardError {
    InvalidArgs,
    UnknownObject,
    UnknownInterface,
    UnknownMethod,
    UnknownProperty,
    PropertyReadOnly,
    Failed,
}

impl StandardError {
    /// Name suffix after `org.freedesktop.DBus.Error.`.
    fn short_name(self) -> &'static str {
        match self {
            Self::InvalidArgs => "InvalidArgs",
            Self::UnknownObject => "UnknownObject",
            Self::UnknownInterface => "UnknownInterface",
            Self::UnknownMethod => "UnknownMethod",
            Self::UnknownProperty => "UnknownProperty",
            Self::PropertyReadOnly => "PropertyReadOnly",
            Self::Failed => "Failed",
        }
    }
}

impl From<StandardError> for MethodError {
    /// Use the short error name as both the name suffix and the message text.
    fn from(error: StandardError) -> Self {
        let short_name = error.short_name();
        Self {
            name: format!("org.freedesktop.DBus.Error.{short_name}"),
            message: short_name.into(),
        }
    }
}

type Handler = Box<dyn FnMut(&Message) -> Result<Vec<Value>, MethodError>>;

pub(crate) struct Method {
    /// Signature the call body must match exactly.
    pub input: String,
    /// Signature the handler result must match exactly.
    pub output: String,
    handler: Handler,
}

pub(crate) struct Property {
    pub value: Value,
    /// Remote `Set` calls may change the value.
    pub writable: bool,
}

#[derive(Default)]
pub struct Interface {
    pub(crate) methods: BTreeMap<String, Method>,
    pub(crate) properties: BTreeMap<String, Property>,
}

impl Interface {
    /// Register a method. Fails when either signature is malformed.
    pub fn method(
        &mut self,
        name: &str,
        input: &str,
        output: &str,
        handler: impl FnMut(&Message) -> Result<Vec<Value>, MethodError> + 'static,
    ) -> std::io::Result<()> {
        Type::parse(input)?;
        Type::parse(output)?;

        let method = Method {
            input: input.into(),
            output: output.into(),
            handler: Box::new(handler),
        };

        self.methods.insert(name.into(), method);
        Ok(())
    }

    pub fn property(&mut self, name: &str, value: Value, writable: bool) {
        self.properties
            .insert(name.into(), Property { value, writable });
    }
}

/// Exported objects: object path, then interface name, then interface.
#[derive(Default)]
pub struct ObjectServer {
    pub(crate) objects: BTreeMap<String, BTreeMap<String, Interface>>,
}

impl ObjectServer {
    /// Remove one interface and forget its object path when it was the last.
    pub fn remove(&mut self, path: &str, name: &str) {
        if let Some(interfaces) = self.objects.get_mut(path) {
            interfaces.remove(name);

            if interfaces.is_empty() {
                self.objects.remove(path);
            }
        }
    }

    pub fn export(&mut self, path: &str, name: &str, interface: Interface) {
        self.objects
            .entry(path.into())
            .or_default()
            .insert(name.into(), interface);
    }

    /// Returns the reply followed by any change signals, ready for Connection::send.
    pub fn dispatch(&mut self, call: &Message) -> Vec<Message> {
        if call.kind != Kind::Call {
            return vec![];
        }

        let mut signals = Vec::new();

        let reply = match self.handle(call, &mut signals) {
            Ok(body) => call.reply(body),
            Err(error) => call.error(&error.name, &error.message),
        };

        if call.flags & NO_REPLY_EXPECTED == 0 {
            signals.insert(0, reply)
        }

        signals
    }

    fn handle(
        &mut self,
        call: &Message,
        signals: &mut Vec<Message>,
    ) -> Result<Vec<Value>, MethodError> {
        let path = call.path.as_deref().unwrap_or("");
        let member = call.member.as_deref().unwrap_or("");
        let interface_name = call.interface.as_deref();

        if interface_name == Some(INTRO) && member == "Introspect" {
            return self.introspect(path, &call.body);
        }

        // The connection answers these, whatever the path.
        if interface_name == Some(PEER) {
            return peer(member, &call.body);
        }

        let interfaces = self
            .objects
            .get_mut(path)
            .ok_or(StandardError::UnknownObject)?;
        if interface_name == Some(PROPS) {
            let request = PropertyRequest {
                path,
                member,
                body: &call.body,
            };

            return dispatch_property(interfaces, request, signals);
        }

        let method = find_method(interfaces, interface_name, member)?;

        if signature(&call.body) != method.input {
            return Err(StandardError::InvalidArgs.into());
        }

        let out = (method.handler)(call)?;

        if signature(&out) != method.output {
            return Err(StandardError::Failed.into());
        }

        Ok(out)
    }

    fn introspect(&self, path: &str, body: &[Value]) -> Result<Vec<Value>, MethodError> {
        if !body.is_empty() {
            return Err(StandardError::InvalidArgs.into());
        }

        let xml = self.xml(path).ok_or(StandardError::UnknownObject)?;

        Ok(vec![Value::String(xml)])
    }
}

/// `Ping` shows that the peer answers; `GetMachineId` names its machine.
fn peer(member: &str, body: &[Value]) -> Result<Vec<Value>, MethodError> {
    match member {
        "Ping" | "GetMachineId" if !body.is_empty() => Err(StandardError::InvalidArgs.into()),
        "Ping" => Ok(vec![]),
        "GetMachineId" => MACHINE_ID_FILES
            .iter()
            .find_map(|file| machine_id(&std::fs::read_to_string(file).ok()?))
            .map(|id| vec![Value::String(id)])
            .ok_or_else(|| StandardError::Failed.into()),
        _ => Err(StandardError::UnknownMethod.into()),
    }
}

/// Where systemd and D-Bus keep the id of the machine.
const MACHINE_ID_FILES: [&str; 2] = ["/etc/machine-id", "/var/lib/dbus/machine-id"];

/// The id in a machine id file: 32 hex digits. Early in the first boot it says "uninitialized".
fn machine_id(text: &str) -> Option<String> {
    let id = text.trim_end();

    (id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| id.to_owned())
}

/// Look a method up on the named interface, or on any interface of the
/// object when the call names none.
fn find_method<'a>(
    interfaces: &'a mut BTreeMap<String, Interface>,
    interface_name: Option<&str>,
    member: &str,
) -> Result<&'a mut Method, MethodError> {
    let method = match interface_name {
        Some(name) => interfaces
            .get_mut(name)
            .ok_or(StandardError::UnknownInterface)?
            .methods
            .get_mut(member),
        None => interfaces
            .values_mut()
            .find_map(|interface| interface.methods.get_mut(member)),
    };

    method.ok_or_else(|| StandardError::UnknownMethod.into())
}

/// A call on `org.freedesktop.DBus.Properties` for one object.
struct PropertyRequest<'a> {
    path: &'a str,
    member: &'a str,
    body: &'a [Value],
}

fn dispatch_property(
    interfaces: &mut BTreeMap<String, Interface>,
    request: PropertyRequest,
    signals: &mut Vec<Message>,
) -> Result<Vec<Value>, MethodError> {
    let Some((Value::String(interface_name), args)) = request.body.split_first() else {
        return Err(StandardError::InvalidArgs.into());
    };

    let interface = interfaces
        .get_mut(interface_name)
        .ok_or(StandardError::UnknownInterface)?;

    match (request.member, args) {
        ("GetAll", []) => Ok(vec![get_all(interface)]),
        ("Get", [Value::String(key)]) => {
            let property = interface
                .properties
                .get(key)
                .ok_or(StandardError::UnknownProperty)?;
            Ok(vec![Value::Variant(Box::new(property.value.clone()))])
        }
        ("Set", [Value::String(key), Value::Variant(new_value)]) => {
            let property = interface
                .properties
                .get_mut(key)
                .ok_or(StandardError::UnknownProperty)?;
            if set_property(property, new_value)? {
                let changed = properties_changed(request.path, interface_name, key, property);
                signals.push(changed)
            }

            Ok(vec![])
        }
        ("Set" | "Get" | "GetAll", _) => Err(StandardError::InvalidArgs.into()),
        _ => Err(StandardError::UnknownMethod.into()),
    }
}

fn get_all(interface: &Interface) -> Value {
    Value::dict_sv(
        interface
            .properties
            .iter()
            .map(|(key, property)| (key.clone(), property.value.clone())),
    )
}

/// Store `new_value` if the property is writable and the type matches.
/// Returns whether the stored value changed.
fn set_property(property: &mut Property, new_value: &Value) -> Result<bool, MethodError> {
    if !property.writable {
        return Err(StandardError::PropertyReadOnly.into());
    }

    if property.value.ty() != new_value.ty() {
        return Err(StandardError::InvalidArgs.into());
    }

    if property.value == *new_value {
        return Ok(false);
    }

    property.value = new_value.clone();

    Ok(true)
}

/// `PropertiesChanged` signal carrying the new value and no invalidations.
fn properties_changed(path: &str, interface_name: &str, key: &str, property: &Property) -> Message {
    let invalidated = Value::Array(Type::Basic(code::STRING), vec![]);
    Message::signal(
        path,
        PROPS,
        "PropertiesChanged",
        vec![
            Value::String(interface_name.into()),
            Value::dict_sv([(key.into(), property.value.clone())]),
            invalidated,
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(member: &str, body: Vec<Value>) -> Message {
        let call = Message::call("org.stilra.Test", "/no/such/object", PEER, member, body);
        let mut replies = ObjectServer::default().dispatch(&call);
        assert_eq!(replies.len(), 1);
        replies.remove(0)
    }

    #[test]
    fn a_ping_is_answered_on_any_path() {
        let reply = ask("Ping", vec![]);
        assert_eq!((reply.kind, reply.body), (Kind::Return, vec![]));
        assert_eq!(ask("Ping", vec![Value::U32(1)]).kind, Kind::Error);
        assert_eq!(ask("Pong", vec![]).kind, Kind::Error);
    }

    #[test]
    fn the_machine_id_is_answered_or_an_error() {
        let reply = ask("GetMachineId", vec![]);
        match reply.kind {
            Kind::Return => {
                assert!(matches!(&reply.body[..], [Value::String(id)] if id.len() == 32));
            }
            kind => assert_eq!(kind, Kind::Error, "a machine without an id"),
        }

        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(machine_id(&format!("{id}\n")).as_deref(), Some(id));
        assert_eq!(machine_id("uninitialized\n"), None);
        assert_eq!(machine_id(""), None);
    }
}
