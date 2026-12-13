//! Zero-dependency JSON & YAML Value AST, parser, serializer, deep-merge, and dotted-path mutator.

mod json;
mod serialize;
mod yaml;

pub use json::parse_json;
pub use serialize::write_json_str;
pub use yaml::{parse_cli_value, parse_yaml, parse_yaml_scalar};

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Seq(Vec<Value>),
    Map(Vec<(String, Value)>), // insertion-order preserving map!
}

impl Value {
    pub fn empty_map() -> Self {
        Value::Map(Vec::new())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Float(f) => Some(*f as i64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_seq(&self) -> Option<&[Value]> {
        match self {
            Value::Seq(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_map(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Map(m) => Some(m.as_slice()),
            _ => None,
        }
    }

    pub fn as_map_mut(&mut self) -> Option<&mut Vec<(String, Value)>> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        if let Value::Map(entries) = self {
            entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
        } else {
            None
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        if let Value::Map(entries) = self {
            entries.iter_mut().rev().find(|(k, _)| k == key).map(|(_, v)| v)
        } else {
            None
        }
    }

    pub fn insert(&mut self, key: impl Into<String>, val: Value) {
        let key = key.into();
        if let Value::Map(entries) = self {
            if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| k == &key) {
                *existing = val;
            } else {
                entries.push((key, val));
            }
        }
    }

    pub fn remove(&mut self, key: &str) {
        if let Value::Map(entries) = self {
            entries.retain(|(k, _)| k != key);
        }
    }

    pub fn get_str(&self, key: &str, default: &str) -> String {
        self.get(key)
            .and_then(|v| match v {
                Value::Str(s) => Some(s.clone()),
                Value::Int(i) => Some(i.to_string()),
                Value::Float(f) => Some(f.to_string()),
                Value::Bool(b) => Some(b.to_string()),
                _ => None,
            })
            .unwrap_or_else(|| default.to_string())
    }

    pub fn get_f32(&self, key: &str, default: f32) -> f32 {
        self.get(key).and_then(|v| v.as_f64()).map(|x| x as f32).unwrap_or(default)
    }

    pub fn get_f64(&self, key: &str, default: f64) -> f64 {
        self.get(key).and_then(|v| v.as_f64()).unwrap_or(default)
    }

    pub fn get_i64(&self, key: &str, default: i64) -> i64 {
        self.get(key).and_then(|v| v.as_i64()).unwrap_or(default)
    }

    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
    }

    pub fn get_string_list(&self, key: &str) -> Option<Vec<String>> {
        self.get(key).and_then(|v| v.as_seq()).map(|seq| {
            seq.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
    }

    pub fn get_string_map(&self, key: &str) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        if let Some(Value::Map(entries)) = self.get(key) {
            for (k, v) in entries {
                if let Some(s) = v.as_str() {
                    out.insert(k.clone(), s.to_string());
                }
            }
        }
        out
    }

    pub fn get_path(&self, dotted: &str) -> Option<&Value> {
        let mut cur = self;
        for part in dotted.split('.').filter(|s| !s.is_empty()) {
            cur = cur.get(part)?;
        }
        Some(cur)
    }

    pub fn set_path(&mut self, dotted: &str, val: Value) -> Result<(), String> {
        let parts: Vec<&str> = dotted.split('.').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return Err("Empty key path".into());
        }
        let mut cur = self;
        for part in &parts[..parts.len() - 1] {
            if !matches!(cur.get(part), Some(Value::Map(_))) {
                cur.insert((*part).to_string(), Value::empty_map());
            }
            cur = cur.get_mut(part).ok_or_else(|| format!("Failed navigating to {part}"))?;
        }
        cur.insert(parts[parts.len() - 1].to_string(), val);
        Ok(())
    }

    pub fn deep_merge(&self, other: &Value) -> Value {
        match (self, other) {
            (Value::Map(a), Value::Map(b)) => {
                let mut out = Value::Map(a.clone());
                for (k, v) in b {
                    if let Some(existing) = out.get(k).cloned() {
                        let merged = existing.deep_merge(v);
                        out.insert(k.clone(), merged);
                    } else {
                        out.insert(k.clone(), v.clone());
                    }
                }
                out
            }
            _ => other.clone(),
        }
    }
}
