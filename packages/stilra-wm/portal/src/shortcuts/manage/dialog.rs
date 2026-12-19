use super::{Env, GlobalShortcuts, Trigger};
use crate::picker::{BindItem, BindOutcome, BindRequest};

use std::{collections::BTreeMap, io};
use stilra_dbus::{Type, Value};

pub(in crate::shortcuts) struct Management(BindRequest);

impl GlobalShortcuts {
    fn managed_items(&self, app_id: &str) -> Vec<BindItem> {
        let mut items = BTreeMap::new();

        for (_, id, trigger) in self.store.entries().filter(|(app, _, _)| *app == app_id) {
            items.insert(
                id,
                BindItem {
                    id: id.into(),
                    description: id.into(),
                    trigger: trigger.into(),
                    conflict: false,
                },
            );
        }

        for session in self
            .sessions
            .values()
            .filter(|session| session.app_id == app_id)
        {
            for bound in session.bound.iter().filter(|bound| !bound.focused) {
                let item = items.entry(&bound.id).or_insert_with(|| BindItem {
                    id: bound.id.clone(),
                    description: bound.id.clone(),
                    trigger: bound.trigger.clone(),
                    conflict: false,
                });

                // A live declaration can override a different saved trigger.
                item.trigger.clone_from(&bound.trigger);
                if !bound.description.is_empty() {
                    item.description.clone_from(&bound.description);
                }
            }
        }

        items.into_values().collect()
    }

    pub(super) fn manage_dialog(
        &mut self,
        app_id: &str,
        env: &mut Env,
    ) -> Result<(), (&'static str, &'static str)> {
        self.manage_dialog_at(app_id, stilra_sys::time::instant(), env)
    }

    pub(in crate::shortcuts) fn manage_dialog_at(
        &mut self,
        app_id: &str,
        now: std::time::Instant,
        env: &mut Env,
    ) -> Result<(), (&'static str, &'static str)> {
        const LIMITS_EXCEEDED: &str = "org.freedesktop.DBus.Error.LimitsExceeded";
        const INVALID_ARGS: &str = "org.freedesktop.DBus.Error.InvalidArgs";
        const MANAGE_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(2);

        if !self.management.is_empty() {
            return Err((LIMITS_EXCEEDED, "shortcut manager already open"));
        }

        if self
            .last_manage
            .is_some_and(|last| now.saturating_duration_since(last) < MANAGE_COOLDOWN)
        {
            return Err((LIMITS_EXCEEDED, "shortcut manager rate limited"));
        }

        let items = self.managed_items(app_id);

        if items.is_empty() {
            return Err((INVALID_ARGS, "no shortcuts for app"));
        }

        self.last_manage = Some(now);
        self.next_ticket += 1;
        let request = BindRequest {
            ticket: self.next_ticket,
            app_id: app_id.into(),
            manage: true,
            focus_available: false,
            items,
        };

        env.picker.bind(request.clone());
        self.management.push(Management(request));
        Ok(())
    }

    pub(in crate::shortcuts) fn management_answer(
        &mut self,
        ticket: u64,
        outcome: &BindOutcome,
        env: &mut Env,
    ) -> io::Result<bool> {
        let Some(index) = self
            .management
            .iter()
            .position(|open| open.0.ticket == ticket)
        else {
            return Ok(false);
        };

        let Management(request) = self.management.remove(index);
        self.last_manage = Some(stilra_sys::time::instant());

        if let BindOutcome::Allow { triggers, .. } = outcome {
            let current = self.managed_items(&request.app_id);

            for (id, trigger) in triggers {
                // perf-ok: security-sensitive path
                let old = request.items.iter().find(|item| item.id == *id);
                let live = current.iter().find(|item| item.id == *id);

                if old != live || old.is_none_or(|item| item.trigger == *trigger) {
                    continue;
                }

                if trigger.is_empty() {
                    self.revoke(&request.app_id, id, env)?;
                } else if let Some(parsed) = Trigger::parse(trigger) {
                    self.set_trigger(&request.app_id, id, trigger, &parsed, env);
                }
            }
        }

        Ok(true)
    }

    pub(super) fn list_managed(&self) -> Value {
        let mut apps: Vec<&str> = self.store.entries().map(|(app, _, _)| app).collect();
        apps.extend(
            self.sessions
                .values()
                .map(|session| session.app_id.as_str()),
        );
        apps.sort_unstable();
        apps.dedup();

        let mut entries = Vec::new();

        for app in apps {
            entries.extend(self.managed_items(app).into_iter().map(|item| {
                Value::Struct(vec![
                    Value::String(app.into()),
                    Value::String(item.id),
                    Value::String(item.description),
                    Value::String(item.trigger),
                ])
            }));
        }

        Value::Array(Type::Struct(vec![Type::Basic('s'); 4]), entries)
    }
}
