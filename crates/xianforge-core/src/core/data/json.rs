//! JSON Parser (RFC 8259).

use super::Value;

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
            } else if b < 0x80 {
                s.push(b as char);
                self.pos += 1;
            } else {
                // Decode a single multi-byte UTF-8 char in O(1) without rescanning the tail.
                let end = (self.pos + 4).min(self.bytes.len());
                let slice = match std::str::from_utf8(&self.bytes[self.pos..end]) {
                    Ok(valid) => valid,
                    Err(e) if e.valid_up_to() > 0 => {
                        std::str::from_utf8(&self.bytes[self.pos..self.pos + e.valid_up_to()])
                            .map_err(|err| err.to_string())?
                    }
                    Err(e) => return Err(e.to_string()),
                };
                let ch = slice.chars().next().ok_or("EOF")?;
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
