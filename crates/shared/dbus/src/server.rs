use crate::{Kind, Message, Type, Value, message::signature};
use std::collections::BTreeMap;
pub(crate) const PROPS: &str = "org.freedesktop.DBus.Properties";
pub(crate) const INTRO: &str = "org.freedesktop.DBus.Introspectable";
pub struct MethodError {
    pub name: String,
    pub message: String,
}

impl MethodError {
    fn standard(name: &str) -> Self {
        Self {
            name: format!("org.freedesktop.DBus.Error.{name}"),
            message: name.into(),
        }
    }
}

type Handler = Box<dyn FnMut(&Message) -> Result<Vec<Value>, MethodError>>;
pub(crate) struct Method {
    pub input: String,
    pub output: String,
    handler: Handler,
}

#[derive(Default)]
pub struct Interface {
    pub(crate) methods: BTreeMap<String, Method>,
    pub(crate) properties: BTreeMap<String, (Value, bool)>,
}

impl Interface {
    pub fn method(
        &mut self,
        name: &str,
        input: &str,
        output: &str,
        handler: impl FnMut(&Message) -> Result<Vec<Value>, MethodError> + 'static,
    ) -> std::io::Result<()> {
        Type::parse(input)?;
        Type::parse(output)?;
        self.methods.insert(
            name.into(),
            Method {
                input: input.into(),
                output: output.into(),
                handler: Box::new(handler),
            },
        );
        Ok(())
    }

    pub fn property(&mut self, name: &str, value: Value, writable: bool) {
        self.properties.insert(name.into(), (value, writable));
    }
}

#[derive(Default)]
pub struct ObjectServer {
    pub(crate) objects: BTreeMap<String, BTreeMap<String, Interface>>,
}

impl ObjectServer {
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
        if call.flags & 1 == 0 {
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
            if !call.body.is_empty() {
                return Err(MethodError::standard("InvalidArgs"));
            }
            return self
                .xml(path)
                .map(|xml| vec![Value::String(xml)])
                .ok_or_else(|| MethodError::standard("UnknownObject"));
        }
        let interfaces = self
            .objects
            .get_mut(path)
            .ok_or_else(|| MethodError::standard("UnknownObject"))?;
        if interface_name == Some(PROPS) {
            return dispatch_property(interfaces, path, member, &call.body, signals);
        }

        let method = if let Some(name) = interface_name {
            interfaces
                .get_mut(name)
                .ok_or_else(|| MethodError::standard("UnknownInterface"))?
                .methods
                .get_mut(member)
        } else {
            interfaces
                .values_mut()
                .find_map(|interface| interface.methods.get_mut(member))
        }
        .ok_or_else(|| MethodError::standard("UnknownMethod"))?;
        if signature(&call.body) != method.input {
            return Err(MethodError::standard("InvalidArgs"));
        }
        let out = (method.handler)(call)?;
        if signature(&out) != method.output {
            return Err(MethodError::standard("Failed"));
        }
        Ok(out)
    }
}

fn dispatch_property(
    interfaces: &mut BTreeMap<String, Interface>,
    path: &str,
    member: &str,
    body: &[Value],
    signals: &mut Vec<Message>,
) -> Result<Vec<Value>, MethodError> {
    let Some((Value::String(name), args)) = body.split_first() else {
        return Err(MethodError::standard("InvalidArgs"));
    };
    let interface = interfaces
        .get_mut(name)
        .ok_or_else(|| MethodError::standard("UnknownInterface"))?;
    match (member, args) {
        ("GetAll", []) => Ok(vec![Value::dict_sv(
            interface
                .properties
                .iter()
                .map(|(key, (value, _))| (key.clone(), value.clone())),
        )]),
        ("Get", [Value::String(key)]) => {
            let (value, _) = interface
                .properties
                .get(key)
                .ok_or_else(|| MethodError::standard("UnknownProperty"))?;
            Ok(vec![Value::Variant(Box::new(value.clone()))])
        }
        ("Set", [Value::String(key), Value::Variant(new)]) => {
            let (old, write) = interface
                .properties
                .get_mut(key)
                .ok_or_else(|| MethodError::standard("UnknownProperty"))?;
            if !*write {
                return Err(MethodError::standard("PropertyReadOnly"));
            }
            if old.ty() != new.ty() {
                return Err(MethodError::standard("InvalidArgs"));
            }
            if old != new.as_ref() {
                *old = *new.clone();
                signals.push(Message::signal(
                    path,
                    PROPS,
                    "PropertiesChanged",
                    vec![
                        Value::String(name.clone()),
                        Value::dict_sv([(key.clone(), old.clone())]),
                        Value::Array(Type::Basic('s'), vec![]),
                    ],
                ))
            }
            Ok(vec![])
        }
        ("Set" | "Get" | "GetAll", _) => Err(MethodError::standard("InvalidArgs")),
        _ => Err(MethodError::standard("UnknownMethod")),
    }
}
