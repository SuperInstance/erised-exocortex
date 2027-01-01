//! The erised canon dialect: `canon = (o) => JSON.stringify(o, Object.keys(o).sort())`.
//!
//! ## Dialect note (corrects the QB6 design report §3.3 prose)
//!
//! The report says "nested objects keep insertion order". Measured against
//! Node v22/v24 (goldens canon/toplevel.json), the REAL semantics are full
//! JSON.stringify replacer-array behavior: the SORTED TOP-LEVEL KEY LIST is
//! applied at EVERY nesting depth as a property list — nested keys not in the
//! list are DROPPED, and surviving nested keys are emitted in LIST order, not
//! insertion order. e.g.
//! `canon({who:"k", scene:{stalls:14, drunk:true}, n:1})` ===
//! `{"n":1,"scene":{},"who":"k"}`.
//! It remains a different dialect from exoj's recursive-sort canon; this port
//! reproduces JS exactly, which is what identity requires. Do not "fix" it.

use crate::json::Value;

/// UTF-16 code-unit ordering = JS default `Array#sort` for strings.
/// For ASCII keys this equals Rust byte ordering; non-BMP keys can differ,
/// so code units are used explicitly.
pub fn cmp_utf16(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// The property list: `Object.keys(o).sort()`, as JSON.stringify builds it.
pub fn canon_key_list(v: &Value) -> Vec<String> {
    let mut keys = v.keys();
    keys.sort_by(|a, b| cmp_utf16(a, b));
    keys
}

/// `JSON.stringify(o, Object.keys(o).sort())` — the sequencer row preimage
/// canon of a payload.
pub fn top_level_canon(v: &Value) -> String {
    let list = canon_key_list(v);
    v.stringify_with_list(&list)
}

/// Same bytes as `top_level_canon`, written into a caller-reused buffer (O2
/// append hot path). For `Obj` payloads the sorted key list borrows the
/// payload's strings (no per-key String allocation); anything else falls
/// back to the allocating path — both run the identical `push_with_list`.
pub fn top_level_canon_into(v: &Value, out: &mut String) {
    match v {
        Value::Obj(pairs) => {
            let mut keys: Vec<&str> = pairs.iter().map(|(k, _)| k.as_str()).collect();
            keys.sort_by(|a, b| cmp_utf16(a, b));
            v.stringify_with_list_into(&keys, out);
        }
        _ => out.push_str(&top_level_canon(v)),
    }
}
