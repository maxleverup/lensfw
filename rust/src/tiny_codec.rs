// D:\Codex Project\QuickLensTranslate\rust\src\tiny_codec.rs
// Language: Rust | File: rust/src/tiny_codec.rs | Runtime: Win32 Native | Target: lensFW

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i] as u32;
        let has1 = i + 1 < data.len();
        let has2 = i + 2 < data.len();
        let b1 = if has1 { data[i + 1] as u32 } else { 0 };
        let b2 = if has2 { data[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(B64_ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if has1 {
            B64_ALPHABET[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if has2 {
            B64_ALPHABET[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
        i += 3;
    }
    out
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((input.len() / 4) * 3 + 4);
    let mut quartet = [0u8; 4];
    let mut qlen = 0usize;
    let mut pad_count = 0usize;

    for &b in input.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            quartet[qlen] = 0;
            qlen += 1;
            pad_count += 1;
        } else if let Some(v) = b64_val(b) {
            if pad_count > 0 {
                return Err("unexpected base64 char after padding".to_string());
            }
            quartet[qlen] = v;
            qlen += 1;
        } else {
            return Err(format!("invalid base64 byte: 0x{b:02X}"));
        }

        if qlen == 4 {
            let n = ((quartet[0] as u32) << 18)
                | ((quartet[1] as u32) << 12)
                | ((quartet[2] as u32) << 6)
                | (quartet[3] as u32);
            out.push(((n >> 16) & 0xFF) as u8);
            if pad_count < 2 {
                out.push(((n >> 8) & 0xFF) as u8);
            }
            if pad_count < 1 {
                out.push((n & 0xFF) as u8);
            }
            qlen = 0;
            pad_count = 0;
        }
    }

    if qlen == 2 {
        let n = ((quartet[0] as u32) << 18) | ((quartet[1] as u32) << 12);
        out.push(((n >> 16) & 0xFF) as u8);
    } else if qlen == 3 {
        let n = ((quartet[0] as u32) << 18) | ((quartet[1] as u32) << 12) | ((quartet[2] as u32) << 6);
        out.push(((n >> 16) & 0xFF) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
    } else if qlen == 1 {
        return Err("truncated base64 tail".to_string());
    }

    Ok(out)
}

pub fn json_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn json_unquote(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "null" || trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with('"') {
        if let Some((s, _)) = parse_json_str(trimmed.as_bytes(), 0) {
            return s;
        }
    }
    trimmed.to_string()
}

pub enum JsonVal {
    Str(String),
    Bool(bool),
    Num(i64),
    Null,
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

fn hex4(b: &[u8], i: usize) -> Option<u16> {
    if i + 4 > b.len() {
        return None;
    }
    let mut val = 0u16;
    for k in 0..4 {
        let d = match b[i + k] {
            b'0'..=b'9' => (b[i + k] - b'0') as u16,
            b'a'..=b'f' => (b[i + k] - b'a' + 10) as u16,
            b'A'..=b'F' => (b[i + k] - b'A' + 10) as u16,
            _ => return None,
        };
        val = (val << 4) | d;
    }
    Some(val)
}

fn parse_json_str(b: &[u8], start: usize) -> Option<(String, usize)> {
    if start >= b.len() || b[start] != b'"' {
        return None;
    }
    let mut out = String::new();
    let mut i = start + 1;
    while i < b.len() {
        let ch_b = b[i];
        if ch_b == b'"' {
            return Some((out, i + 1));
        }
        if ch_b == b'\\' {
            i += 1;
            if i >= b.len() {
                return None;
            }
            match b[i] {
                b'"' => {
                    out.push('"');
                    i += 1;
                }
                b'\\' => {
                    out.push('\\');
                    i += 1;
                }
                b'/' => {
                    out.push('/');
                    i += 1;
                }
                b'b' => {
                    out.push('\u{08}');
                    i += 1;
                }
                b'f' => {
                    out.push('\u{0C}');
                    i += 1;
                }
                b'n' => {
                    out.push('\n');
                    i += 1;
                }
                b'r' => {
                    out.push('\r');
                    i += 1;
                }
                b't' => {
                    out.push('\t');
                    i += 1;
                }
                b'u' => {
                    i += 1;
                    let code1 = hex4(b, i)?;
                    i += 4;
                    if (0xD800..=0xDBFF).contains(&code1)
                        && i + 6 <= b.len()
                        && b[i] == b'\\'
                        && b[i + 1] == b'u'
                    {
                        if let Some(code2) = hex4(b, i + 2) {
                            if (0xDC00..=0xDFFF).contains(&code2) {
                                let cp = 0x10000
                                    + (((code1 as u32 - 0xD800) << 10) | (code2 as u32 - 0xDC00));
                                if let Some(c) = char::from_u32(cp) {
                                    out.push(c);
                                }
                                i += 6;
                                continue;
                            }
                        }
                    }
                    if let Some(c) = char::from_u32(code1 as u32) {
                        out.push(c);
                    }
                }
                other => {
                    out.push(other as char);
                    i += 1;
                }
            }
        } else {
            let chunk_start = i;
            while i < b.len() && b[i] != b'"' && b[i] != b'\\' {
                i += 1;
            }
            let chunk = std::str::from_utf8(&b[chunk_start..i]).ok()?;
            out.push_str(chunk);
        }
    }
    None
}

fn skip_nested(b: &[u8], start: usize) -> usize {
    let mut i = start;
    let mut depth = 0usize;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'"' {
                in_str = false;
            }
        } else {
            match c {
                b'"' => in_str = true,
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return i + 1;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    b.len()
}

pub fn parse_json_object(input: &str) -> Option<Vec<(String, JsonVal)>> {
    let b = input.as_bytes();
    let mut i = skip_ws(b, 0);
    if i >= b.len() || b[i] != b'{' {
        return None;
    }
    i += 1;
    let mut pairs = Vec::new();
    loop {
        i = skip_ws(b, i);
        if i >= b.len() {
            break;
        }
        if b[i] == b'}' {
            return Some(pairs);
        }
        if b[i] == b',' {
            i += 1;
            continue;
        }
        let (key, next_i) = parse_json_str(b, i)?;
        i = skip_ws(b, next_i);
        if i >= b.len() || b[i] != b':' {
            return None;
        }
        i = skip_ws(b, i + 1);
        if i >= b.len() {
            return None;
        }
        let val = match b[i] {
            b'"' => {
                let (s, end_i) = parse_json_str(b, i)?;
                i = end_i;
                JsonVal::Str(s)
            }
            b'{' | b'[' => {
                i = skip_nested(b, i);
                JsonVal::Null
            }
            b't' if b[i..].starts_with(b"true") => {
                i += 4;
                JsonVal::Bool(true)
            }
            b'f' if b[i..].starts_with(b"false") => {
                i += 5;
                JsonVal::Bool(false)
            }
            b'n' if b[i..].starts_with(b"null") => {
                i += 4;
                JsonVal::Null
            }
            c if c == b'-' || c.is_ascii_digit() => {
                let num_start = i;
                i += 1;
                while i < b.len()
                    && (b[i].is_ascii_digit() || matches!(b[i], b'.' | b'e' | b'E' | b'+' | b'-'))
                {
                    i += 1;
                }
                let raw_num = std::str::from_utf8(&b[num_start..i]).unwrap_or("0");
                let n = raw_num
                    .parse::<i64>()
                    .or_else(|_| raw_num.parse::<f64>().map(|f| f as i64))
                    .unwrap_or(0);
                JsonVal::Num(n)
            }
            _ => return None,
        };
        pairs.push((key, val));
    }
    None
}

pub fn obj_str<'a>(obj: &'a [(String, JsonVal)], key: &str) -> Option<&'a str> {
    obj.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
        JsonVal::Str(s) => Some(s.as_str()),
        _ => None,
    })
}

pub fn obj_bool(obj: &[(String, JsonVal)], key: &str) -> Option<bool> {
    obj.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
        JsonVal::Bool(b) => Some(*b),
        _ => None,
    })
}

pub fn obj_i64(obj: &[(String, JsonVal)], key: &str) -> Option<i64> {
    obj.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
        JsonVal::Num(n) => Some(*n),
        _ => None,
    })
}

pub fn obj_usize(obj: &[(String, JsonVal)], key: &str) -> Option<usize> {
    obj_i64(obj, key).map(|n| n.max(0) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn large_payload_linear_time() {
        let raw_bytes: Vec<u8> = (0..(1_125_000usize)).map(|i| (i % 251) as u8).collect();
        let b64 = base64_encode(&raw_bytes);
        let payload = format!(
            "{{\"ok\":true,\"source\":\"dom-img\",\"dataUrl\":{}}}",
            json_quote(&format!("data:image/png;base64,{b64}"))
        );
        let quoted_outer = json_quote(&payload);

        let t0 = Instant::now();
        let unquoted = json_unquote(&quoted_outer);
        let obj = parse_json_object(&unquoted).expect("parse object");
        assert_eq!(obj_bool(&obj, "ok"), Some(true));
        let du = obj_str(&obj, "dataUrl").expect("dataUrl");
        let comma = du.find(',').expect("comma");
        let decoded = base64_decode(&du[comma + 1..]).expect("base64 decode");
        let elapsed_ms = t0.elapsed().as_millis();

        assert_eq!(decoded.len(), raw_bytes.len());
        assert_eq!(decoded, raw_bytes);
        assert!(elapsed_ms < 100, "expected <100ms, got {elapsed_ms}ms");
    }
}
