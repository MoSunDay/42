//! Clean Blueprint YAML Parser (supports nested maps, block/flow seqs, inline maps, quotes, comments).

use super::{parse_json, Value};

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
            } else if rest.starts_with('{') || rest.starts_with('[') {
                items.push(parse_yaml_scalar(rest));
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
