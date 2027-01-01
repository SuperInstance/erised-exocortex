//! Minimal JSON value model with exact ECMAScript `JSON.stringify` semantics.
//!
//! Zero deps. Objects are insertion-ordered `Vec<(String, Value)>` (like V8
//! property order for non-index keys). `Undefined` exists because engine.mjs
//! payload objects can hold `undefined` values, which `JSON.stringify` drops
//! from objects and renders as `null` inside arrays.

use crate::jsnum::{js_number, js_number_into};

#[derive(Clone, Debug)]
pub enum Value {
    /// JS `undefined` — never produced by JSON.parse, only by construction.
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Value>),
    /// Object: insertion-ordered pairs. Duplicate keys: last value wins at the
    /// first occurrence's position (matches V8 CreateDataProperty replay).
    Obj(Vec<(String, Value)>),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Undefined, Value::Undefined) => true,
            (Value::Null, Value::Null) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Num(a), Value::Num(b)) => a.to_bits() == b.to_bits(),
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Arr(a), Value::Arr(b)) => a == b,
            (Value::Obj(a), Value::Obj(b)) => a == b,
            _ => false,
        }
    }
}

pub fn obj(entries: Vec<(&str, Value)>) -> Value {
    Value::Obj(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}
pub fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}
pub fn n(v: f64) -> Value {
    Value::Num(v)
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn get_mut_inner(&mut self, key: &str) -> Option<&mut Value> {
        if let Value::Obj(pairs) = self {
            return pairs.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v);
        }
        None
    }
    pub fn pairs_mut(&mut self) -> &mut Vec<(String, Value)> {
        match self {
            Value::Obj(p) => p,
            _ => {
                // arrays and scalars have no object pairs; return a dangling
                // empty vec is impossible without unsafe, so panic loudly in
                // debug and no-op via static is also impossible — callers use
                // this only on objects; assert.
                panic!("pairs_mut on non-object")
            }
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        matches!(self, Value::Obj(pairs) if pairs.iter().any(|(k, _)| k == key))
    }
    pub fn set(&mut self, key: &str, v: Value) {
        if let Value::Obj(pairs) = self {
            for p in pairs.iter_mut() {
                if p.0 == key {
                    p.1 = v;
                    return;
                }
            }
            pairs.push((key.to_string(), v));
        }
    }
    /// Array items as a slice (empty for non-arrays).
    pub fn items(&self) -> &[Value] {
        match self {
            Value::Arr(a) => a,
            _ => &[],
        }
    }

    /// Object pairs as a slice (empty for non-objects) — insertion order.
    pub fn pairs(&self) -> &[(String, Value)] {
        match self {
            Value::Obj(p) => p,
            _ => &[],
        }
    }

    pub fn keys(&self) -> Vec<String> {
        match self {
            Value::Obj(pairs) => pairs.iter().map(|(k, _)| k.clone()).collect(),
            Value::Arr(xs) => (0..xs.len()).map(|i| i.to_string()).collect(),
            _ => Vec::new(),
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        if let Value::Num(x) = self {
            Some(*x)
        } else {
            None
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Value::Str(x) = self {
            Some(x)
        } else {
            None
        }
    }
    /// JS `Boolean(v)` truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Undefined | Value::Null => false,
            Value::Bool(b) => *b,
            Value::Num(x) => *x != 0.0 && !x.is_nan(),
            Value::Str(t) => !t.is_empty(),
            Value::Arr(_) | Value::Obj(_) => true,
        }
    }

    /// JS `String(v)` for our value domain (no symbols).
    pub fn to_js_string(&self) -> String {
        match self {
            Value::Undefined => "undefined".into(),
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Num(x) => js_number(*x).unwrap_or_else(|| "NaN".into()),
            Value::Str(t) => t.clone(),
            Value::Arr(xs) => xs
                .iter()
                .map(|e| match e {
                    Value::Undefined | Value::Null => String::new(),
                    other => other.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
            Value::Obj(_) => "[object Object]".into(),
        }
    }

    /// JS `${v}` — identical to String(v) for our domain.
    pub fn template(&self) -> String {
        self.to_js_string()
    }

    /// JS `Number(v)` coercion (ToNumber) for arithmetic sites (`?? 0` guards
    /// undefined separately upstream).
    pub fn to_number(&self) -> f64 {
        match self {
            Value::Undefined => f64::NAN,
            Value::Null => 0.0,
            Value::Bool(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            Value::Num(x) => *x,
            Value::Str(t) => number_from_str(t),
            Value::Arr(xs) => {
                // ToPrimitive: 0 elems -> "", 1 elem -> its string, else NaN-ish
                match xs.len() {
                    0 => 0.0,
                    1 => match &xs[0] {
                        Value::Obj(_) => f64::NAN,
                        v => number_from_str(&v.to_js_string()),
                    },
                    _ => f64::NAN,
                }
            }
            Value::Obj(_) => f64::NAN,
        }
    }

    /// Plain `JSON.stringify(v)` (no replacer, no indent).
    pub fn stringify(&self) -> String {
        let mut out = String::new();
        push_plain(&mut out, self);
        out
    }

    /// `JSON.stringify(v, null, 2)` — exactly V8's two-space pretty form.
    pub fn stringify_pretty2(&self) -> String {
        let mut out = String::new();
        push_pretty(&mut out, self, 2, 0);
        out
    }

    /// `JSON.stringify(v, propertyList)` where propertyList is an ordered
    /// key list — the erised canon primitive (see crate::canon).
    pub fn stringify_with_list(&self, list: &[String]) -> String {
        let mut out = String::new();
        push_with_list(&mut out, self, list);
        out
    }

    /// Same bytes as `stringify_with_list`, written into a caller-reused
    /// buffer with a borrowed key list (O2 append hot path — no per-call
    /// String and no per-key allocations).
    pub fn stringify_with_list_into(&self, list: &[&str], out: &mut String) {
        push_with_list(out, self, list);
    }
}

fn push_num(out: &mut String, x: f64) {
    // O2: digits written straight into `out` (js_number_into is byte-identical
    // to js_number; JSON.stringify(NaN/Infinity) === "null")
    if !js_number_into(out, x) {
        out.push_str("null");
    }
}

pub fn quote_json(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_plain(out: &mut String, v: &Value) {
    match v {
        Value::Undefined => {} // caller must not invoke on a top-level undefined value in an obj slot
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(x) => push_num(out, *x),
        Value::Str(t) => quote_json(out, t),
        Value::Arr(xs) => {
            out.push('[');
            for (i, e) in xs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                match e {
                    Value::Undefined | Value::Null => out.push_str("null"),
                    other => push_plain(out, other),
                }
            }
            out.push(']');
        }
        Value::Obj(pairs) => {
            out.push('{');
            let mut first = true;
            for (k, val) in pairs {
                if matches!(val, Value::Undefined) {
                    continue;
                }
                if !first {
                    out.push(',');
                }
                first = false;
                quote_json(out, k);
                out.push(':');
                push_plain(out, val);
            }
            out.push('}');
        }
    }
}

fn push_pretty(out: &mut String, v: &Value, step: usize, depth: usize) {
    let inner = " ".repeat(step * (depth + 1));
    let outer = " ".repeat(step * depth);
    match v {
        Value::Undefined => out.push_str("null"),
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(x) => push_num(out, *x),
        Value::Str(t) => quote_json(out, t),
        Value::Arr(xs) => {
            if xs.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (i, e) in xs.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                out.push_str(&inner);
                let slot = match e {
                    Value::Undefined => Value::Null,
                    other => other.clone(),
                };
                push_pretty(out, &slot, step, depth + 1);
            }
            out.push('\n');
            out.push_str(&outer);
            out.push(']');
        }
        Value::Obj(pairs) => {
            let entries: Vec<&(String, Value)> = pairs
                .iter()
                .filter(|(_, val)| !matches!(val, Value::Undefined))
                .collect();
            if entries.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for (i, (k, val)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                out.push_str(&inner);
                quote_json(out, k);
                out.push_str(": ");
                push_pretty(out, val, step, depth + 1);
            }
            out.push('\n');
            out.push_str(&outer);
            out.push('}');
        }
    }
}

fn push_with_list<S: AsRef<str>>(out: &mut String, v: &Value, list: &[S]) {
    match v {
        Value::Undefined => {}
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(x) => push_num(out, *x),
        Value::Str(t) => quote_json(out, t),
        Value::Arr(xs) => {
            out.push('[');
            for (i, e) in xs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                match e {
                    Value::Undefined | Value::Null => out.push_str("null"),
                    other => push_with_list(out, other, list),
                }
            }
            out.push(']');
        }
        Value::Obj(pairs) => {
            // SerializeJSONProperty with a PropertyList: iterate the LIST (not
            // the object's own order), emit key iff value present & defined.
            out.push('{');
            let mut first = true;
            for key in list {
                let key = key.as_ref();
                let val = match pairs
                    .iter()
                    .find(|(k, _)| k.as_str() == key)
                    .map(|(_, v)| v)
                {
                    Some(v) if !matches!(v, Value::Undefined) => v,
                    _ => continue,
                };
                if !first {
                    out.push(',');
                }
                first = false;
                quote_json(out, key);
                out.push(':');
                push_with_list(out, val, list);
            }
            out.push('}');
        }
    }
}

// ------------------------------------------------------------------ parsing

#[derive(Debug)]
pub struct ParseError(pub String);

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "JSON Parse error: {}", self.0)
    }
}
impl std::error::Error for ParseError {}

struct Parser<'a> {
    src: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.i < self.src.len() {
            match self.src[self.i] {
                b' ' | b'\t' | b'\n' | b'\r' => self.i += 1,
                _ => break,
            }
        }
    }
    fn peek(&self) -> Option<u8> {
        self.src.get(self.i).copied()
    }
    fn eat(&mut self, lit: &str) -> Result<(), ParseError> {
        if self.src[self.i..].starts_with(lit.as_bytes()) {
            self.i += lit.len();
            Ok(())
        } else {
            Err(ParseError(format!("unexpected token at byte {}", self.i)))
        }
    }
    fn value(&mut self) -> Result<Value, ParseError> {
        self.ws();
        match self.peek() {
            Some(b'n') => {
                self.eat("null")?;
                Ok(Value::Null)
            }
            Some(b't') => {
                self.eat("true")?;
                Ok(Value::Bool(true))
            }
            Some(b'f') => {
                self.eat("false")?;
                Ok(Value::Bool(false))
            }
            Some(b'"') => Ok(Value::Str(self.string()?)),
            Some(b'[') => {
                self.i += 1;
                let mut xs = Vec::new();
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(Value::Arr(xs));
                }
                loop {
                    xs.push(self.value()?);
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Value::Arr(xs));
                        }
                        _ => return Err(ParseError(format!("expected , or ] at byte {}", self.i))),
                    }
                }
            }
            Some(b'{') => {
                self.i += 1;
                let mut pairs: Vec<(String, Value)> = Vec::new();
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(Value::Obj(pairs));
                }
                loop {
                    self.ws();
                    if self.peek() != Some(b'"') {
                        return Err(ParseError(format!("expected key at byte {}", self.i)));
                    }
                    let key = self.string()?;
                    self.ws();
                    self.eat(":")?;
                    let v = self.value()?;
                    // duplicate key: update in place, keep first position (V8)
                    if let Some(p) = pairs.iter_mut().find(|(k, _)| *k == key) {
                        p.1 = v;
                    } else {
                        pairs.push((key, v));
                    }
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Value::Obj(pairs));
                        }
                        _ => {
                            return Err(ParseError(format!("expected , or }} at byte {}", self.i)))
                        }
                    }
                }
            }
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            _ => Err(ParseError(format!("unexpected input at byte {}", self.i))),
        }
    }
    fn number(&mut self) -> Result<Value, ParseError> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.src[start..self.i])
            .map_err(|_| ParseError("non-utf8 number".into()))?;
        // Rust from_str is correctly rounded, same target value as V8's parse.
        text.parse::<f64>()
            .map(Value::Num)
            .map_err(|_| ParseError(format!("bad number {text:?}")))
    }
    fn string(&mut self) -> Result<String, ParseError> {
        self.i += 1; // opening quote
        let mut out = String::new();
        loop {
            let c = self
                .peek()
                .ok_or_else(|| ParseError("unterminated string".into()))?;
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = self.peek().ok_or_else(|| ParseError("bad escape".into()))?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let cp = self.hex4()?;
                            // combine surrogate pairs like V8
                            if (0xD800..0xDC00).contains(&cp)
                                && self.peek() == Some(b'\\')
                                && self.src.get(self.i + 1) == Some(&b'u')
                            {
                                let save = self.i;
                                self.i += 2;
                                let lo = self.hex4()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    let ch = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                    out.push(char::from_u32(ch).unwrap_or('\u{fffd}'));
                                    continue;
                                }
                                self.i = save;
                            }
                            out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                        }
                        _ => return Err(ParseError("bad escape char".into())),
                    }
                }
                _ => {
                    // raw utf8 byte
                    let start = self.i - 1;
                    let len = utf8_len(c);
                    if start + len > self.src.len() {
                        return Err(ParseError("truncated utf8".into()));
                    }
                    let sl = std::str::from_utf8(&self.src[start..start + len])
                        .map_err(|_| ParseError("invalid utf8 in string".into()))?;
                    out.push_str(sl);
                    self.i += len - 1;
                }
            }
        }
    }
    fn hex4(&mut self) -> Result<u32, ParseError> {
        if self.i + 4 > self.src.len() {
            return Err(ParseError("short \\u".into()));
        }
        let t = std::str::from_utf8(&self.src[self.i..self.i + 4])
            .map_err(|_| ParseError("bad \\u".into()))?;
        let v = u32::from_str_radix(t, 16).map_err(|_| ParseError("bad \\u digits".into()))?;
        self.i += 4;
        Ok(v)
    }
}

fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

/// `JSON.parse`-equivalent for the value grammar (no reviver).
pub fn parse(src: &str) -> Result<Value, ParseError> {
    let mut p = Parser {
        src: src.as_bytes(),
        i: 0,
    };
    let v = p.value()?;
    p.ws();
    if p.i != p.src.len() {
        return Err(ParseError("trailing characters".into()));
    }
    Ok(v)
}

/// JS `JSON.parse(JSON.stringify(v))` — the deep copy play.mjs uses.
impl Value {
    pub fn deep_copy_json(&self) -> Result<Value, ParseError> {
        parse(&self.stringify())
    }
}

// ------------------------------------------------ JS numeric string coercion

const JS_WS: &[char] = &[
    '\t', '\n', '\u{0b}', '\u{0c}', '\r', ' ', '\u{a0}', '\u{1680}', '\u{2000}', '\u{2001}',
    '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}',
    '\u{200a}', '\u{2028}', '\u{2029}', '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
];

fn trim_js_ws(s: &str) -> &str {
    let start = s.find(|c: char| !JS_WS.contains(&c)).unwrap_or(s.len());
    let end = s.rfind(|c: char| !JS_WS.contains(&c)).unwrap_or(0);
    if start >= s.len() {
        ""
    } else {
        &s[start..end + 1]
    }
}

/// JS `Number(str)` (decimal + hex + Infinity; NaN otherwise).
pub fn number_from_str(s: &str) -> f64 {
    let t = trim_js_ws(s);
    if t.is_empty() {
        return 0.0;
    }
    if t.eq_ignore_ascii_case("infinity") || t == "+Infinity" {
        return f64::INFINITY;
    }
    if t == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    let (sign, rest) = match t.as_bytes()[0] {
        b'+' => (1.0, &t[1..]),
        b'-' => (-1.0, &t[1..]),
        _ => (1.0, t),
    };
    if rest.starts_with("0x") || rest.starts_with("0X") {
        return u64::from_str_radix(&rest[2..], 16)
            .map(|v| sign * v as f64)
            .unwrap_or(f64::NAN);
    }
    // plain decimal — Rust parse matches V8 on all JSON-shaped decimals
    match rest.parse::<f64>() {
        Ok(v) => sign * v,
        Err(_) => f64::NAN,
    }
}

/// JS `parseFloat(str)`: decimal-only prefix, `0x1f` -> 0.
pub fn parse_float_prefix(s: &str) -> f64 {
    let t = trim_js_ws(s);
    let b = t.as_bytes();
    let mut j = 0usize;
    if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
        j += 1;
    }
    if t[j..].starts_with("Infinity") {
        return if b[0] == b'-' {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let mut any = false;
    while j < b.len() && b[j].is_ascii_digit() {
        j += 1;
        any = true;
    }
    if j < b.len() && b[j] == b'.' {
        let save = j;
        j += 1;
        let mut frac = false;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
            frac = true;
        }
        if !frac {
            j = save;
        }
        any = any || frac;
    }
    if !any {
        return f64::NAN;
    }
    let mut end = j;
    if j < b.len() && (b[j] == b'e' || b[j] == b'E') {
        let save = j;
        j += 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let mut exp_any = false;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
            exp_any = true;
        }
        if exp_any {
            end = j;
        } else {
            let _ = save;
        }
    }
    t[..end].parse::<f64>().unwrap_or(f64::NAN)
}
