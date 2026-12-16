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

    pub(super) fn manage_dialog(&mut self, app_id: &str, env: &mut Env) {
        if self.management.iter().any(|open| open.0.app_id == app_id) {
            return;
        }

        self.next_ticket += 1;
        let request = BindRequest {
            ticket: self.next_ticket,
            app_id: app_id.into(),
            manage: true,
            focus_available: false,
            items: self.managed_items(app_id),
        };

        env.picker.bind(request.clone());
        self.management.push(Management(request));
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
