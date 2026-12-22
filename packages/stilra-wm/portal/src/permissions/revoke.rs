//! Revoke and Forget: after the grant entry is gone, remove the app's
//! permission on every frontend restore token that points at it.
//!
//! The frontend stores persistent tokens in PermissionStore table `screencast`:
//! entry id = token, permissions `{app_id: ["yes"]}`, data = restore_data
//! `(suv)`. `List`, `Lookup` each token, and `DeletePermission` where vendor is
//! `wm` and the `grant` hint equals the revoked id. Old tokens then fall back
//! to the picker.
use crate::{
    dbus::bus::{Awaiting, Bus},
    permissions::grants,
};

use std::io;
use stilra_dbus::{Kind, Message, Value};

const STORE: &str = "org.freedesktop.impl.portal.PermissionStore";
const STORE_PATH: &str = "/org/freedesktop/impl/portal/PermissionStore";
const TABLE: &str = "screencast";

/// The revoked grant a PermissionStore reply belongs to.
#[derive(Clone, Debug)]
pub struct Revoked {
    pub id: String,
    pub app_key: String,
}

#[derive(Debug)]
pub enum Step {
    List(Revoked),
    Lookup { revoked: Revoked, token: String },
    Done,
}

fn store_call(member: &str, mut arguments: Vec<Value>) -> Message {
    arguments.insert(0, Value::String(TABLE.into()));

    Message::call(STORE, STORE_PATH, STORE, member, arguments)
}

/// Starts the PermissionStore cleanup for a grant already removed locally.
pub fn start(bus: &mut Bus, revoked: Revoked) -> io::Result<()> {
    bus.call(
        store_call("List", vec![]),
        Awaiting::Revoke(Step::List(revoked)),
    )
}

/// Advances the cleanup. Errors (no store, unknown table) end it.
pub fn reply(bus: &mut Bus, step: Step, reply: &Message) -> io::Result<()> {
    if reply.kind != Kind::Return {
        return Ok(());
    }

    match (step, reply.body.as_slice()) {
        (Step::List(revoked), [Value::Array(_, tokens)]) => {
            for token in tokens {
                let Value::String(token) = token else {
                    continue;
                };

                let lookup = store_call("Lookup", vec![Value::String(token.clone())]);

                let step = Step::Lookup {
                    revoked: revoked.clone(),
                    token: token.clone(),
                };

                bus.call(lookup, Awaiting::Revoke(step))?;
            }

            Ok(())
        }
        (Step::Lookup { revoked, token }, [_, data]) if points_at(data, &revoked.id) => {
            let delete = store_call(
                "DeletePermission",
                vec![Value::String(token), Value::String(revoked.app_key)],
            );

            bus.call(delete, Awaiting::Revoke(Step::Done))
        }
        _ => Ok(()),
    }
}

/// True when token data is `wm` restore_data naming `grant_id`.
fn points_at(data: &Value, grant_id: &str) -> bool {
    let mut data = data;

    // Lookup returns the stored variant; unwrap it down to the struct.
    while let Value::Variant(inner) = data {
        data = inner;
    }

    grants::restore_id(data).is_some_and(|id| id == grant_id)
}
