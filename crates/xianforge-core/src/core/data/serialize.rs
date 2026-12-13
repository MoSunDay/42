//! JSON & YAML serializers for [`Value`].

use super::Value;

impl Value {
    // ---- JSON Serializer ----
    pub fn to_json_compact(&self) -> String {
        let mut buf = String::new();
        self.write_json(&mut buf, false, 0);
        buf
    }

    pub fn to_json_pretty(&self) -> String {
        let mut buf = String::new();
        self.write_json(&mut buf, true, 0);
        buf
    }

    fn write_json(&self, out: &mut String, pretty: bool, indent: usize) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Int(i) => out.push_str(&i.to_string()),
            Value::Float(f) => {
                if f.is_finite() {
                    let s = format!("{f}");
                    out.push_str(&s);
                } else {
                    out.push('0');
                }
            }
            Value::Str(s) => write_json_str(out, s),
            Value::Seq(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                let simple = items.iter().all(|x| matches!(x, Value::Int(_) | Value::Float(_) | Value::Bool(_)));
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                        if pretty && simple {
                            out.push(' ');
                        }
                    }
                    if pretty && !simple {
                        out.push('\n');
                        push_indent(out, indent + 2);
                    }
                    item.write_json(out, pretty, indent + 2);
                }
                if pretty && !simple {
                    out.push('\n');
                    push_indent(out, indent);
                }
                out.push(']');
            }
            Value::Map(entries) => {
                if entries.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push('{');
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if pretty {
                        out.push('\n');
                        push_indent(out, indent + 2);
                    }
                    write_json_str(out, k);
                    out.push(':');
                    if pretty {
                        out.push(' ');
                    }
                    v.write_json(out, pretty, indent + 2);
                }
                if pretty {
                    out.push('\n');
                    push_indent(out, indent);
                }
                out.push('}');
            }
        }
    }

    // ---- YAML Serializer ----
    pub fn to_yaml(&self) -> String {
        let mut out = String::new();
        self.write_yaml(&mut out, 0);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out
    }

    fn write_yaml(&self, out: &mut String, indent: usize) {
        match self {
            Value::Map(entries) => {
                for (k, v) in entries {
                    push_indent(out, indent);
                    out.push_str(k);
                    match v {
                        Value::Map(m) if !m.is_empty() => {
                            out.push_str(":\n");
                            v.write_yaml(out, indent + 2);
                        }
                        Value::Seq(s) if !s.is_empty() && s.iter().any(|x| matches!(x, Value::Map(_) | Value::Seq(_))) => {
                            out.push_str(":\n");
                            v.write_yaml(out, indent + 2);
                        }
                        _ => {
                            out.push_str(": ");
                            write_yaml_inline(out, v);
                            out.push('\n');
                        }
                    }
                }
            }
            Value::Seq(items) => {
                for item in items {
                    push_indent(out, indent);
                    if let Value::Map(m) = item {
                        if m.is_empty() {
                            out.push_str("- {}\n");
                        } else {
                            out.push_str("- ");
                            for (i, (k, v)) in m.iter().enumerate() {
                                if i > 0 {
                                    push_indent(out, indent + 2);
                                }
                                out.push_str(k);
                                if matches!(v, Value::Map(sub) if !sub.is_empty()) {
                                    out.push_str(":\n");
                                    v.write_yaml(out, indent + 4);
                                } else {
                                    out.push_str(": ");
                                    write_yaml_inline(out, v);
                                    out.push('\n');
                                }
                            }
                        }
                    } else {
                        out.push_str("- ");
                        write_yaml_inline(out, item);
                        out.push('\n');
                    }
                }
            }
            _ => {
                push_indent(out, indent);
                write_yaml_inline(out, self);
                out.push('\n');
            }
        }
    }
}

fn push_indent(out: &mut String, n: usize) {
    for _ in 0..n {
        out.push(' ');
    }
}

pub fn write_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_yaml_inline(out: &mut String, v: &Value) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => out.push_str(&i.to_string()),
        Value::Float(f) => out.push_str(&format!("{f}")),
        Value::Str(s) => {
            let needs_quote = s.is_empty()
                || s.starts_with('#')
                || s.contains(": ")
                || s.contains('\n')
                || s.contains('"')
                || s.starts_with('[')
                || s.starts_with('{')
                || matches!(s.as_str(), "true" | "false" | "null" | "yes" | "no");
            if needs_quote {
                write_json_str(out, s);
            } else {
                out.push_str(s);
            }
        }
        Value::Seq(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_yaml_inline(out, item);
            }
            out.push(']');
        }
        Value::Map(m) => {
            out.push('{');
            for (i, (k, val)) in m.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(k);
                out.push_str(": ");
                write_yaml_inline(out, val);
            }
            out.push('}');
        }
    }
}
