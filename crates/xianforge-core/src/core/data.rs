//! Zero-dependency JSON & YAML Value AST, parser, serializer, deep-merge, and dotted-path mutator.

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
                    out.push_str("0");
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

// ============================================================
// JSON Parser (RFC 8259)
// ============================================================

pub fn parse_json(input: &str) -> Result<Value, String> {
    let mut p = JsonParser { bytes: input.as_bytes(), pos: 0 };
    p.skip_ws();
    let v = p.parse_val()?;
    p.skip_ws();
    Ok(v)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\n' | b'\r' | b'\t') {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self) -> Result<Value, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_obj(),
            Some(b'[') => self.parse_arr(),
            Some(b'"') => Ok(Value::Str(self.parse_str()?)),
            Some(b't') => {
                self.expect(b"true")?;
                Ok(Value::Bool(true))
            }
            Some(b'f') => {
                self.expect(b"false")?;
                Ok(Value::Bool(false))
            }
            Some(b'n') => {
                self.expect(b"null")?;
                Ok(Value::Null)
            }
            Some(c) if c == b'-' || c.is_ascii_digit() => self.parse_num(),
            Some(c) => Err(format!("Unexpected byte '{}' at pos {}", c as char, self.pos)),
            None => Err("Unexpected EOF in JSON".into()),
        }
    }

    fn expect(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("Expected '{}' at pos {}", String::from_utf8_lossy(lit), self.pos))
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err("Expected '\"'".into());
        }
        self.pos += 1;
        let mut s = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(s);
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err("Unterminated escape".into());
                }
                match self.bytes[self.pos] {
                    b'"' => { s.push('"'); self.pos += 1; }
                    b'\\' => { s.push('\\'); self.pos += 1; }
                    b'/' => { s.push('/'); self.pos += 1; }
                    b'n' => { s.push('\n'); self.pos += 1; }
                    b'r' => { s.push('\r'); self.pos += 1; }
                    b't' => { s.push('\t'); self.pos += 1; }
                    b'b' => { s.push('\u{0008}'); self.pos += 1; }
                    b'f' => { s.push('\u{000C}'); self.pos += 1; }
                    b'u' => {
                        self.pos += 1;
                        if self.pos + 4 > self.bytes.len() {
                            return Err("Short \\u escape".into());
                        }
                        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4]).map_err(|e| e.to_string())?;
                        let code = u16::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                        self.pos += 4;
                        if (0xD800..=0xDBFF).contains(&code) && self.bytes[self.pos..].starts_with(b"\\u") && self.pos + 6 <= self.bytes.len() {
                            let hex2 = std::str::from_utf8(&self.bytes[self.pos + 2..self.pos + 6]).map_err(|e| e.to_string())?;
                            let low = u16::from_str_radix(hex2, 16).map_err(|e| e.to_string())?;
                            self.pos += 6;
                            let combined = 0x10000 + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                            if let Some(ch) = char::from_u32(combined) {
                                s.push(ch);
                            }
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            s.push(ch);
                        }
                    }
                    other => {
                        s.push(other as char);
                        self.pos += 1;
                    }
                }
            } else {
                // Decode full UTF-8 char
                let rest = std::str::from_utf8(&self.bytes[self.pos..]).map_err(|e| e.to_string())?;
                let ch = rest.chars().next().ok_or("EOF")?;
                s.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err("Unterminated JSON string".into())
    }

    fn parse_num(&mut self) -> Result<Value, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let mut is_float = false;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if matches!(b, b'.' | b'e' | b'E' | b'+' | b'-') {
                is_float = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
        if is_float {
            slice.parse::<f64>().map(Value::Float).map_err(|e| e.to_string())
        } else {
            slice.parse::<i64>().map(Value::Int).map_err(|e| e.to_string())
        }
    }

    fn parse_arr(&mut self) -> Result<Value, String> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Seq(items));
        }
        loop {
            items.push(self.parse_val()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => { self.pos += 1; }
                Some(b']') => { self.pos += 1; break; }
                _ => return Err(format!("Expected ',' or ']' at pos {}", self.pos)),
            }
        }
        Ok(Value::Seq(items))
    }

    fn parse_obj(&mut self) -> Result<Value, String> {
        self.pos += 1;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Map(entries));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at pos {}", self.pos));
            }
            self.pos += 1;
            let v = self.parse_val()?;
            entries.push((k, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => { self.pos += 1; }
                Some(b'}') => { self.pos += 1; break; }
                _ => return Err(format!("Expected ',' or '}}' at pos {}", self.pos)),
            }
        }
        Ok(Value::Map(entries))
    }
}

// ============================================================
// Clean Blueprint YAML Parser (supports nested maps, block/flow seqs, inline maps, quotes, comments)
// ============================================================

pub fn parse_yaml(input: &str) -> Result<Value, String> {
    let trimmed = input.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return parse_json(trimmed);
    }
    let mut lines: Vec<(usize, String)> = Vec::new();
    for raw in input.lines() {
        let cleaned = strip_yaml_comment(raw);
        let t = cleaned.trim();
        if t.is_empty() || t == "---" || t == "..." {
            continue;
        }
        let indent = cleaned.chars().take_while(|c| *c == ' ').count();
        lines.push((indent, t.to_string()));
    }
    if lines.is_empty() {
        return Ok(Value::empty_map());
    }
    let mut idx = 0usize;
    let base_indent = lines[0].0;
    parse_yaml_block(&lines, &mut idx, base_indent)
}

fn strip_yaml_comment(line: &str) -> String {
    let mut in_sq = false;
    let mut in_dq = false;
    let mut prev = ' ';
    let mut out = String::new();
    for ch in line.chars() {
        if ch == '\'' && !in_dq {
            in_sq = !in_sq;
        } else if ch == '"' && !in_sq && prev != '\\' {
            in_dq = !in_dq;
        } else if ch == '#' && !in_sq && !in_dq && (prev == ' ' || prev == '\t' || out.is_empty()) {
            break;
        }
        out.push(ch);
        prev = ch;
    }
    out
}

fn parse_yaml_block(lines: &[(usize, String)], idx: &mut usize, min_indent: usize) -> Result<Value, String> {
    if *idx >= lines.len() {
        return Ok(Value::Null);
    }
    let is_seq = lines[*idx].1.starts_with("- ") || lines[*idx].1 == "-";
    if is_seq {
        let mut items = Vec::new();
        while *idx < lines.len() && lines[*idx].0 == min_indent {
            let line = &lines[*idx].1;
            if !(line.starts_with("- ") || line == "-") {
                break;
            }
            let rest = if line.len() > 2 { line[2..].trim() } else { "" };
            *idx += 1;
            if rest.is_empty() {
                if *idx < lines.len() && lines[*idx].0 > min_indent {
                    let sub_ind = lines[*idx].0;
                    items.push(parse_yaml_block(lines, idx, sub_ind)?);
                } else {
                    items.push(Value::Null);
                }
            } else if let Some((k, v_str)) = split_yaml_kv(rest) {
                let mut map = Value::empty_map();
                if v_str.is_empty() {
                    if *idx < lines.len() && lines[*idx].0 > min_indent + 2 {
                        let sub_ind = lines[*idx].0;
                        map.insert(k, parse_yaml_block(lines, idx, sub_ind)?);
                    } else {
                        map.insert(k, Value::Null);
                    }
                } else {
                    map.insert(k, parse_yaml_scalar(v_str));
                }
                // Consume sibling keys at indent > min_indent
                if *idx < lines.len() && lines[*idx].0 > min_indent {
                    let item_indent = lines[*idx].0;
                    if let Value::Map(more) = parse_yaml_block(lines, idx, item_indent)? {
                        for (mk, mv) in more {
                            map.insert(mk, mv);
                        }
                    }
                }
                items.push(map);
            } else {
                items.push(parse_yaml_scalar(rest));
            }
        }
        Ok(Value::Seq(items))
    } else {
        let mut entries = Vec::new();
        while *idx < lines.len() && lines[*idx].0 == min_indent {
            let line = &lines[*idx].1;
            if line.starts_with("- ") || line == "-" {
                break;
            }
            let (k, v_str) = split_yaml_kv(line)
                .ok_or_else(|| format!("Invalid YAML mapping line: '{line}'"))?;
            *idx += 1;
            if v_str.is_empty() {
                if *idx < lines.len()
                    && (lines[*idx].0 > min_indent
                        || (lines[*idx].0 == min_indent
                            && (lines[*idx].1.starts_with("- ") || lines[*idx].1 == "-")))
                {
                    let sub_ind = lines[*idx].0;
                    let sub_val = parse_yaml_block(lines, idx, sub_ind)?;
                    entries.push((k, sub_val));
                } else {
                    entries.push((k, Value::Null));
                }
            } else {
                entries.push((k, parse_yaml_scalar(v_str)));
            }
        }
        Ok(Value::Map(entries))
    }
}

fn split_yaml_kv(s: &str) -> Option<(String, &str)> {
    let mut in_sq = false;
    let mut in_dq = false;
    let bytes = s.as_bytes();
    for (i, ch) in s.char_indices() {
        if ch == '\'' && !in_dq {
            in_sq = !in_sq;
        } else if ch == '"' && !in_sq {
            in_dq = !in_dq;
        } else if ch == ':' && !in_sq && !in_dq {
            let next_ok = i + 1 == bytes.len() || bytes[i + 1] == b' ';
            if next_ok {
                let raw_k = s[..i].trim().trim_matches('"').trim_matches('\'');
                let rest = s[i + 1..].trim();
                return Some((raw_k.to_string(), rest));
            }
        }
    }
    None
}

pub fn parse_yaml_scalar(s: &str) -> Value {
    let t = s.trim();
    if t.is_empty() || matches!(t, "null" | "~" | "Null" | "NULL") {
        return Value::Null;
    }
    if t == "true" || t == "True" {
        return Value::Bool(true);
    }
    if t == "false" || t == "False" {
        return Value::Bool(false);
    }
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        return Value::Str(t[1..t.len() - 1].replace("\\\"", "\"").replace("\\n", "\n"));
    }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = t[1..t.len() - 1].trim();
        if inner.is_empty() {
            return Value::Seq(Vec::new());
        }
        let parts = split_flow_items(inner);
        return Value::Seq(parts.into_iter().map(|p| parse_yaml_scalar(&p)).collect());
    }
    if t.starts_with('{') && t.ends_with('}') {
        let inner = t[1..t.len() - 1].trim();
        if inner.is_empty() {
            return Value::empty_map();
        }
        let mut entries = Vec::new();
        for part in split_flow_items(inner) {
            if let Some((k, v)) = split_yaml_kv(&part) {
                entries.push((k, parse_yaml_scalar(v)));
            }
        }
        return Value::Map(entries);
    }
    if let Ok(i) = t.parse::<i64>() {
        return Value::Int(i);
    }
    if let Ok(f) = t.parse::<f64>() {
        return Value::Float(f);
    }
    Value::Str(t.to_string())
}

fn split_flow_items(s: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut in_sq = false;
    let mut in_dq = false;
    for ch in s.chars() {
        match ch {
            '\'' if !in_dq => { in_sq = !in_sq; cur.push(ch); }
            '"' if !in_sq => { in_dq = !in_dq; cur.push(ch); }
            '[' | '{' if !in_sq && !in_dq => { depth += 1; cur.push(ch); }
            ']' | '}' if !in_sq && !in_dq => { depth -= 1; cur.push(ch); }
            ',' if depth == 0 && !in_sq && !in_dq => {
                items.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        items.push(cur.trim().to_string());
    }
    items
}

pub fn parse_cli_value(s: &str) -> Value {
    let t = s.trim();
    if t.starts_with('#') && (t.len() == 4 || t.len() == 7) {
        return Value::Str(t.to_string());
    }
    parse_yaml_scalar(t)
}
