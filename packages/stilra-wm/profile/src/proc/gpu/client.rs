//! One fdinfo observation; duplicated descriptors share one client observation.

use crate::drm::{self, Counter};
use crate::json::{Dict, Value};
use crate::obj;

pub(super) struct Client {
    pub device: Option<String>,
    pub client_id: Option<String>,
    pub driver: Option<String>,
    pub identified: bool,
    pub fds: Vec<String>,
    pub nodes: Vec<String>,
    pub raw: Vec<Value>,
    pub memory: Vec<Counter>,
    pub engines: Dict,
    pub reasons: Vec<String>,
}

pub(super) fn assign(map: &mut Dict, key: String, value: Value) {
    let value = match map.get(&key) {
        Some(previous) if previous != &value => Value::Null,
        _ => value,
    };
    map.insert(key, value);
}

fn field(fields: &[(String, String)], name: &str) -> Option<String> {
    let values: Vec<&str> = fields
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.trim())
        .collect();
    let first = *values.first()?;
    (!first.is_empty() && values.iter().all(|value| *value == first)).then(|| first.to_string())
}

impl Client {
    pub fn unavailable(fd: String, node: String, reason: &str) -> Self {
        Self {
            device: None,
            client_id: None,
            driver: None,
            identified: false,
            fds: vec![fd],
            nodes: vec![node],
            raw: Vec::new(),
            memory: Vec::new(),
            engines: Dict::new(),
            reasons: vec![reason.to_string()],
        }
    }

    fn identity(&mut self, fields: &[(String, String)]) {
        self.driver = field(fields, "drm-driver");
        self.client_id = field(fields, "drm-client-id")
            .and_then(|value| drm::unsigned(&value))
            .map(|value| value.to_string());
        let pdev_present = fields.iter().any(|(key, _)| key == "drm-pdev");
        self.device = field(fields, "drm-pdev")
            .filter(|value| drm::pci_device(value))
            .map(|value| value.to_ascii_lowercase());
        self.identified = self.client_id.is_some() && (!pdev_present || self.device.is_some());

        if self.driver.is_none() {
            self.reasons.push("driver_identity_unavailable".into());
        }

        if !self.identified {
            self.reasons.push("client_identity_unavailable".into());
        }

        if self.device.is_none() {
            self.reasons.push("device_identity_unavailable".into());
        }
    }

    pub fn parse(fd: String, node: String, text: &str) -> Self {
        let mut client = Self::unavailable(fd, node, "");
        client.reasons.clear();
        let mut fields = Vec::new();

        for line in text.lines().filter(|line| line.starts_with("drm-")) {
            if let Some((key, value)) = line.split_once(':') {
                client.raw.push(obj! { "key" => key, "value" => value });
                fields.push((key.to_string(), value.to_string()));
            } else {
                client.raw.push(obj! { "line" => line });
                client.reasons.push("malformed_fdinfo_line".into());
            }
        }

        client.identity(&fields);

        for (key, value) in fields {
            if let Some(counter) = drm::text_counter(&key, &value) {
                if counter.bytes.is_none() {
                    client.reasons.push("invalid_memory_counter".into());
                }

                client.memory.push(counter);
            } else if drm::memory_family(&key) {
                client.reasons.push("invalid_counter_name".into());
            } else if key.starts_with("drm-engine-") && !key.starts_with("drm-engine-capacity-") {
                let words: Vec<&str> = value.split_whitespace().collect();
                let counter = match words.as_slice() {
                    _ if key == "drm-engine-" || key.chars().any(char::is_whitespace) => None,
                    [number, "ns"] => drm::unsigned(number),
                    _ => None,
                };

                if counter.is_none() {
                    client.reasons.push("invalid_engine_counter".into());
                }

                assign(&mut client.engines, key, counter.into());
            }
        }

        if client.memory.is_empty() {
            client.reasons.push("memory_counters_unavailable".into());
        }

        client
    }

    pub fn identity_key(&self) -> Option<(Option<String>, String)> {
        self.identified.then(|| {
            (
                self.device.clone(),
                self.client_id.clone().unwrap_or_default(),
            )
        })
    }

    pub fn scope(&self) -> &'static str {
        if !self.identified {
            "unavailable"
        } else if self.device.is_some() {
            "device_client"
        } else {
            "global_client"
        }
    }

    pub fn rows(&self) -> Vec<Value> {
        let mut rows = drm::memory_rows(&self.memory);

        for row in &mut rows {
            row.set("device", self.device.clone());
            row.set("client_id", self.client_id.clone());
            row.set("identity_scope", self.scope());
            row.set("fd", self.fds.first().cloned());

            if !self.identified && !row["bytes"].is_null() {
                row.set("status", "partial");
                row.set("identity_reason", "client_identity_unavailable");
            }
        }

        rows
    }

    pub fn metadata(&self) -> Value {
        obj! {
            "device" => self.device.clone(),
            "client_id" => self.client_id.clone(),
            "driver" => self.driver.clone(),
            "identity_scope" => self.scope(),
            "fds" => self.fds.clone(),
            "nodes" => self.nodes.clone(),
            "raw" => self.raw.clone(),
            "reasons" => self.reasons.clone(),
        }
    }
}
