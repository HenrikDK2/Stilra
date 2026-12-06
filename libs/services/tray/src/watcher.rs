use std::io;
use stilra_dbus::{Interface, Message, ObjectServer, Proxy, Type, Value};

pub(super) const NAME: &str = "org.kde.StatusNotifierWatcher";
pub(super) const PATH: &str = "/StatusNotifierWatcher";
pub(super) const WATCHER: Proxy<'static> = Proxy::new(PATH, NAME);

pub(super) const ITEM_REGISTERED: &str = "StatusNotifierItemRegistered";
pub(super) const ITEM_UNREGISTERED: &str = "StatusNotifierItemUnregistered";

pub(super) fn snapshot(items: impl Iterator<Item = String>) -> Value {
    Value::Array(Type::Basic('s'), items.map(Value::String).collect())
}

pub(super) fn dispatch(call: &Message, items: Value) -> io::Result<Vec<Message>> {
    let mut objects = ObjectServer::default();
    let mut watcher = Interface::default();
    watcher.method("RegisterStatusNotifierItem", "s", "", |_| Ok(vec![]))?;
    watcher.method("RegisterStatusNotifierHost", "s", "", |_| Ok(vec![]))?;
    watcher.property("RegisteredStatusNotifierItems", items, false);
    watcher.property("IsStatusNotifierHostRegistered", Value::Bool(true), false);
    watcher.property("ProtocolVersion", Value::I32(0), false);
    objects.export(PATH, NAME, watcher);

    Ok(objects.dispatch(call))
}

pub(super) fn address<'a>(value: &'a str, sender: &'a str) -> Option<(&'a str, &'a str)> {
    if value.starts_with('/') {
        return Some((sender, value));
    }

    let name = value.split('/').next()?;
    let path = value
        .get(name.len()..)?
        .strip_prefix('/')
        .map_or("/StatusNotifierItem", |_| &value[name.len()..]);

    (!name.is_empty()).then_some((name, path))
}
