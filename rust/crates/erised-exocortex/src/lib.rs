#![forbid(unsafe_code)]
//! # erised-exocortex
//!
//! Rust rebuild of `exocortex.mjs` (autopilot layer, wave-66 layer F) over the
//! `erised-seq` ledger. QB6 §5.3 Lane C. JS is the oracle; bit-exactness is
//! identity. Zero deps except the sibling `erised-seq` path crate.
//!
//! Dialect notes (verified against Node v22/v24, see rust/goldens):
//! * `divergence` receipts round with JS `Math.round` (half toward +INF) and
//!   the ROUNDED values are what get hashed into the chain.
//! * Compiler tie-breaks use `localeCompare` in JS; this port uses UTF-16
//!   code-unit ordering. The goldens' data (lowercase ASCII names) is
//!   identical under both; the proxy is documented, not silent.
//! * Deadband wire shape `{expected, weights, max}` + ExoJ `{...,provenance}`
//!   is exported as the family envelope per QB6 §7.

use erised_seq::canon::cmp_utf16;
use erised_seq::jsnum::{js_number, js_round, js_to_fixed};
use erised_seq::json::{number_from_str, obj, parse_float_prefix, s, Value};
use erised_seq::seq::{Op, SeqError, Sequencer};

// IEEE JS Math.max/min propagate NaN; Rust f64::max/min swallow it.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        b
    } else {
        a
    }
}
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        b
    } else {
        a
    }
}
fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    js_min(hi, js_max(lo, x))
}

fn def<'a>(v: Option<&'a Value>, fallback: &'a Value) -> &'a Value {
    match v {
        Some(Value::Undefined) | Some(Value::Null) | None => fallback,
        Some(x) => x,
    }
}

// ------------------------------------------------------------------ divergence

/// Envelope divergence in [0,1]: weighted key mismatch, numeric keys
/// normalized, missing keys full weight (exocortex.mjs `divergence`).
pub fn divergence(exoj: &Value, state: Option<&Value>) -> f64 {
    let deadband = exoj.get("deadband").unwrap_or(&Value::Undefined);
    let expected = deadband.get("expected").unwrap_or(&Value::Undefined);
    let weights = deadband.get("weights").unwrap_or(&Value::Undefined);
    let mut cost = 0.0f64;
    let mut total = 0.0f64;
    // Borrowed walk: `expected.pairs()` yields (key, want) directly — no
    // `keys()` Vec<String>, no expected/weights/want/got clones (O1 class A,
    // QB7b §2.3). Arithmetic order is byte-for-byte the port's original.
    for (k, want) in expected.pairs() {
        let wv = weights.get(k);
        let w = match wv {
            None | Some(Value::Undefined) | Some(Value::Null) => 0.1,
            Some(v) => v.to_number(),
        };
        total += w;
        let got = state.and_then(|st| st.get(k)).unwrap_or(&Value::Undefined);
        if matches!(got, Value::Undefined | Value::Null) {
            cost += w;
            continue;
        }
        if let (Value::Num(want), Value::Num(got)) = (want, got) {
            let (want, got) = (*want, *got);
            cost += w * js_min(1.0, (got - want).abs() / js_max(1.0, want.abs()));
        } else if !js_string_eq(want, got) {
            cost += w;
        }
    }
    for (wk, wv) in weights.pairs() {
        if !expected.contains(wk) {
            let w = wv.to_number();
            total += w;
            if state.map(|st| st.contains(wk)).unwrap_or(false) {
                cost += w;
            }
        }
    }
    if total == 0.0 {
        0.0
    } else {
        cost / total
    }
}

/// `want.to_js_string() != got.to_js_string()` without the allocations on the
/// variants the deadband walk actually hits (Str/Bool/Num). Exotic shapes fall
/// back to the original allocated comparison — same result, byte-identical.
fn js_string_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Str(x), Value::Bool(y)) => *x == if *y { "true" } else { "false" },
        (Value::Bool(x), Value::Str(y)) => *y == if *x { "true" } else { "false" },
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Num(x), Value::Str(y)) => js_to_string_eq(*x, y),
        (Value::Str(x), Value::Num(y)) => js_to_string_eq(*y, x),
        (Value::Num(x), Value::Num(y)) => js_to_string_eq(*x, &js_number_str(*y)),
        _ => a.to_js_string() == b.to_js_string(),
    }
}

fn js_number_str(x: f64) -> String {
    js_number(x).unwrap_or_else(|| "NaN".into())
}

fn js_to_string_eq(x: f64, sref: &str) -> bool {
    match js_number(x) {
        Some(t) => t == sref,
        None => "NaN" == sref,
    }
}

/// The mechanical move: first matching policy rule wins. NO model, NO tokens.
pub fn auto_move(exoj: &Value, state: &Value) -> Option<Value> {
    let policy: Vec<Value> = match exoj.get("policy") {
        Some(Value::Arr(a)) => a.clone(),
        _ => return None,
    };
    for rule in &policy {
        let when = rule.get("when").cloned().unwrap_or(Value::Undefined);
        let when = if matches!(when, Value::Undefined | Value::Null) {
            obj(vec![])
        } else {
            when
        };
        let hit = when.keys().iter().all(|k| {
            let st = state.get(k).cloned().unwrap_or(Value::Undefined);
            let wv = when.get(k).cloned().unwrap_or(Value::Undefined);
            st.to_js_string() == wv.to_js_string()
        });
        if hit {
            return rule.get("move").cloned();
        }
    }
    None
}

/// `(divergence, breach, margin)` without the Value envelope — O1 fix class B
/// (QB7b §2.3). Same arithmetic, same strict-breach seam; `deadband_verdict`
/// is now the thin oracle-shaped wrapper over it.
pub fn deadband_verdict_scalars(exoj: &Value, state: &Value) -> (f64, bool, f64) {
    let d = divergence(exoj, Some(state));
    let max = exoj
        .get("deadband")
        .and_then(|db| db.get("max"))
        .map(|v| v.to_number())
        .unwrap_or(f64::NAN);
    (d, d > max, max - d)
}

/// `{divergence, breach, margin}` — breach iff d > max STRICT (the pin seam).
pub fn deadband_verdict(exoj: &Value, state: &Value) -> Value {
    let (d, breach, margin) = deadband_verdict_scalars(exoj, state);
    obj(vec![
        ("divergence", Value::Num(d)),
        ("breach", Value::Bool(breach)),
        ("margin", Value::Num(margin)),
    ])
}

// ------------------------------------------------------- typed deadband view

/// Precompiled, borrowed view of `exoj.deadband` (O1 fix class C, QB7b §2.3
/// "typed PATROL/deadband struct for the bench + hot path; Value API remains").
/// `compile` walks expected/weights ONCE; each `divergence` call then touches
/// only `state`. Accumulation order is unchanged from the Value-API path
/// (expected pairs in insertion order, then weights-only keys in insertion
/// order), so results are bit-identical — see `t_o1_*` differential tests.
#[derive(Debug)]
pub struct DeadbandView<'a> {
    entries: Vec<(&'a str, f64, Want<'a>)>,
    extras: Vec<(&'a str, f64)>,
    max: f64,
}

#[derive(Debug)]
enum Want<'a> {
    Num(f64),
    /// Pre-rendered `String(v)` for Str/Bool wants (bools borrow 'static text).
    Str(&'a str),
    /// Everything else: rendered once at compile time.
    Other(String),
}

impl<'a> DeadbandView<'a> {
    /// Snapshot the envelope. No arithmetic happens here beyond ToNumber on
    /// weights/max — the same coercions the Value-API path re-derives per call.
    pub fn compile(exoj: &'a Value) -> Self {
        let deadband = exoj.get("deadband").unwrap_or(&Value::Undefined);
        let expected = deadband.get("expected").unwrap_or(&Value::Undefined);
        let weights = deadband.get("weights").unwrap_or(&Value::Undefined);
        let mut entries = Vec::with_capacity(expected.pairs().len());
        for (k, want) in expected.pairs() {
            let w = match weights.get(k) {
                None | Some(Value::Undefined) | Some(Value::Null) => 0.1,
                Some(v) => v.to_number(),
            };
            let want = match want {
                Value::Num(x) => Want::Num(*x),
                Value::Str(t) => Want::Str(t),
                Value::Bool(b) => Want::Str(if *b { "true" } else { "false" }),
                other => Want::Other(other.to_js_string()),
            };
            entries.push((k.as_str(), w, want));
        }
        let mut extras = Vec::new();
        for (wk, wv) in weights.pairs() {
            if !expected.contains(wk) {
                extras.push((wk.as_str(), wv.to_number()));
            }
        }
        let max = deadband
            .get("max")
            .map(|v| v.to_number())
            .unwrap_or(f64::NAN);
        Self {
            entries,
            extras,
            max,
        }
    }

    /// Bit-identical to `divergence(exoj, state)` for the `exoj` this view was
    /// compiled from (state may differ freely).
    pub fn divergence(&self, state: Option<&Value>) -> f64 {
        let mut cost = 0.0f64;
        let mut total = 0.0f64;
        for (k, w, want) in &self.entries {
            total += w;
            let got = state.and_then(|st| st.get(k)).unwrap_or(&Value::Undefined);
            if matches!(got, Value::Undefined | Value::Null) {
                cost += w;
                continue;
            }
            match (want, got) {
                (Want::Num(x), Value::Num(y)) => {
                    let (x, y) = (*x, *y);
                    cost += w * js_min(1.0, (y - x).abs() / js_max(1.0, x.abs()));
                }
                _ => {
                    if want_ne_got(want, got) {
                        cost += w;
                    }
                }
            }
        }
        for (wk, w) in &self.extras {
            total += w;
            if state.map(|st| st.contains(wk)).unwrap_or(false) {
                cost += w;
            }
        }
        if total == 0.0 {
            0.0
        } else {
            cost / total
        }
    }

    /// `(divergence, breach, margin)`; same strict seam as the Value API.
    pub fn verdict(&self, state: &Value) -> (f64, bool, f64) {
        let d = self.divergence(Some(state));
        (d, d > self.max, self.max - d)
    }
}

/// `String(want) != String(got)` without allocating on the common variants;
/// exotic shapes fall back to the original allocated comparison.
fn want_ne_got(want: &Want, got: &Value) -> bool {
    match (want, got) {
        (Want::Str(t), Value::Str(u)) => *t != u,
        (Want::Str(t), Value::Bool(b)) => *t != if *b { "true" } else { "false" },
        (Want::Str(t), Value::Num(x)) => !js_to_string_eq(*x, t),
        (Want::Num(x), Value::Str(t)) => !js_to_string_eq(*x, t),
        (Want::Num(x), Value::Bool(b)) => !js_to_string_eq(*x, if *b { "true" } else { "false" }),
        (Want::Str(t), other) => *t != other.to_js_string(),
        (Want::Num(x), other) => js_number_str(*x) != other.to_js_string(),
        (Want::Other(s), other) => *s != other.to_js_string(),
    }
}

// -------------------------------------------------------------------- compiler

#[derive(Clone, Debug, Default)]
pub struct CompileOpts {
    pub min_occurrences: Option<f64>,
    pub min_payoff: Option<f64>,
    pub margin: Option<f64>,
}

pub const COMPILE_DEFAULTS: (f64, f64, f64) = (3.0, 0.0, 0.1); // minOcc, minPayoff, margin

/// Strategy rows -> ExoJs (exocortex.mjs `compileExoJs`). Deterministic:
/// sorted group keys, stable tie-breaks. Returns owned Value ExoJs in the
/// wire shape {exoj, version, owner, triggerShape, policy,
/// deadband{expected,weights,max}, provenance{nights,occurrences,payoff,variance}}.
pub fn compile_exojs(rows: &[Value], opts: Option<&CompileOpts>) -> Vec<Value> {
    let o = opts.cloned().unwrap_or_default();
    let (d_min, d_payoff, d_margin) = COMPILE_DEFAULTS;
    let min_occ = o.min_occurrences.unwrap_or(d_min);
    let min_payoff = o.min_payoff.unwrap_or(d_payoff);
    let margin = o.margin.unwrap_or(d_margin);

    // group by `${who}|${shape}`, rows in input order
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let key = format!(
            "{}|{}",
            r.get("who")
                .cloned()
                .unwrap_or(Value::Undefined)
                .to_js_string(),
            r.get("shape")
                .cloned()
                .unwrap_or(Value::Undefined)
                .to_js_string()
        );
        if let Some(g) = groups.iter_mut().find(|(k, _)| *k == key) {
            g.1.push(i);
        } else {
            groups.push((key, vec![i]));
        }
    }
    // [...groups.entries()].sort() — default sort on entries; keys decide
    groups.sort_by(|a, b| cmp_utf16(&a.0, &b.0));

    let mut out: Vec<Value> = Vec::new();
    for (key, idxs) in groups {
        let group: Vec<&Value> = idxs.iter().map(|i| &rows[*i]).collect();
        if (group.len() as f64) < min_occ {
            continue;
        }
        let mut parts = key.splitn(2, '|');
        let who = parts.next().unwrap_or_default().to_string();
        let shape = parts.next().unwrap_or_default().to_string();

        // dominant move: most common, tie -> higher mean payoff, then name
        let mut by_move: Vec<(Value, Vec<usize>)> = Vec::new(); // raw move key (=== semantics)
        for (gi, r) in group.iter().enumerate() {
            let mv = r.get("move").cloned().unwrap_or(Value::Undefined);
            if let Some(e) = by_move.iter_mut().find(|(k, _)| strict_eq(k, &mv)) {
                e.1.push(gi);
            } else {
                by_move.push((mv, vec![gi]));
            }
        }
        let mut ranked: Vec<(Value, f64, f64)> = by_move
            .iter()
            .map(|(mv, gi)| {
                let n = gi.len() as f64;
                let payoff = gi
                    .iter()
                    .map(|i| {
                        group[*i]
                            .get("payoff")
                            .map(|v| v.to_number())
                            .unwrap_or(f64::NAN)
                    })
                    .fold(0.0f64, |a, b| a + b)
                    / gi.len() as f64;
                (mv.clone(), n, payoff)
            })
            .collect();
        ranked.sort_by(|a, b| {
            // JS comparator (a, b) => b.n - a.n || b.payoff - a.payoff || cmp
            let d1 = b.1 - a.1;
            if !d1.is_nan() && d1 != 0.0 {
                return if d1 > 0.0 {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Less
                };
            }
            let d2 = b.2 - a.2;
            if !d2.is_nan() && d2 != 0.0 {
                return if d2 > 0.0 {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Less
                };
            }
            cmp_utf16(&a.0.to_js_string(), &b.0.to_js_string())
        });
        let (top_move, top_n, top_payoff) = ranked[0].clone();
        if top_n / (group.len() as f64) < 0.5 {
            continue;
        }
        if top_payoff < min_payoff {
            continue;
        }

        // scene keys: unique across group rows, sorted
        let mut scene_keys: Vec<String> = Vec::new();
        for r in &group {
            if let Some(sc) = r.get("scene") {
                for k in sc.keys() {
                    if !scene_keys.contains(&k) {
                        scene_keys.push(k);
                    }
                }
            }
        }
        scene_keys.sort_by(|a, b| cmp_utf16(a, b));
        if scene_keys.len() < 2 {
            continue;
        }

        // policy rules from the dominant move's rows
        struct RuleEntry {
            id: String,
            key: String,
            value: Value,
            rows: Vec<usize>,
        }
        let mut rule_map: Vec<RuleEntry> = Vec::new();
        for (gi, r) in group.iter().enumerate() {
            if !strict_eq(r.get("move").unwrap_or(&Value::Undefined), &top_move) {
                continue;
            }
            if let Some(sc) = r.get("scene") {
                for (k, v) in sc.pairs() {
                    let id = format!("{}={}", k, v.to_js_string());
                    if let Some(e) = rule_map.iter_mut().find(|e| e.id == id) {
                        e.rows.push(gi);
                    } else {
                        rule_map.push(RuleEntry {
                            id,
                            key: k.clone(),
                            value: v.clone(),
                            rows: vec![gi],
                        });
                    }
                }
            }
        }
        let mut eligible: Vec<&RuleEntry> = rule_map
            .iter()
            .filter(|e| {
                e.rows.len() >= 2
                    && e.rows
                        .iter()
                        .map(|i| {
                            group[*i]
                                .get("payoff")
                                .map(|v| v.to_number())
                                .unwrap_or(f64::NAN)
                        })
                        .fold(0.0f64, |a, b| a + b)
                        / e.rows.len() as f64
                        >= top_payoff
            })
            .collect();
        eligible.sort_by(|a, b| {
            let d = b.rows.len() as f64 - a.rows.len() as f64;
            if d != 0.0 {
                return if d > 0.0 {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Less
                };
            }
            cmp_utf16(&a.key, &b.key)
        });
        let mut policy: Vec<Value> = eligible
            .iter()
            .take(4)
            .map(|e| {
                obj(vec![
                    ("when", obj(vec![(e.key.as_str(), e.value.clone())])),
                    ("move", top_move.clone()),
                ])
            })
            .collect();
        policy.push(obj(vec![("when", obj(vec![])), ("move", top_move.clone())]));

        // envelope: mode of observed scene values; weight: observation freq
        let mut expected: Vec<(String, Value)> = Vec::new();
        let mut weights: Vec<(String, Value)> = Vec::new();
        for k in &scene_keys {
            let vals: Vec<String> = group
                .iter()
                .map(|r| {
                    r.get("scene")
                        .and_then(|sc| sc.get(k))
                        .cloned()
                        .unwrap_or(Value::Undefined)
                        .to_js_string()
                })
                .filter(|v| v != "undefined")
                .collect();
            if vals.is_empty() {
                continue;
            }
            let mut tally: Vec<(String, usize)> = Vec::new();
            for v in &vals {
                if let Some(e) = tally.iter_mut().find(|(t, _)| t == v) {
                    e.1 += 1;
                } else {
                    tally.push((v.clone(), 1));
                }
            }
            tally.sort_by(|a, b| {
                let d = b.1 as f64 - a.1 as f64;
                if d != 0.0 {
                    return if d > 0.0 {
                        std::cmp::Ordering::Greater
                    } else {
                        std::cmp::Ordering::Less
                    };
                }
                cmp_utf16(&a.0, &b.0)
            });
            let mode = tally[0].0.clone();
            let is_num = vals
                .iter()
                .all(|v| !parse_float_prefix(v).is_nan() && number_from_str(v).is_finite());
            expected.push((
                k.clone(),
                if is_num {
                    Value::Num(parse_float_prefix(&mode))
                } else {
                    s(mode)
                },
            ));
            weights.push((
                k.clone(),
                Value::Num(js_round(vals.len() as f64 / group.len() as f64 * 100.0) / 100.0),
            ));
        }

        let mean = group
            .iter()
            .map(|r| r.get("payoff").map(|v| v.to_number()).unwrap_or(f64::NAN))
            .fold(0.0f64, |a, b| a + b)
            / group.len() as f64;
        let sq = group
            .iter()
            .map(|r| {
                let x = r.get("payoff").map(|v| v.to_number()).unwrap_or(f64::NAN) - mean;
                x * x
            })
            .fold(0.0f64, |a, b| a + b);
        let variance = js_round(sq / group.len() as f64 * 1e4) / 1e4;
        let max = clamp(2.0 * variance.sqrt() + margin, 0.15, 0.6);

        // provenance nights: unique (=== on raw), sorted by ToString
        let mut nights: Vec<Value> = Vec::new();
        for r in &group {
            let nv = r.get("night").cloned().unwrap_or(Value::Undefined);
            if !nights.iter().any(|x| strict_eq(x, &nv)) {
                nights.push(nv);
            }
        }
        nights.sort_by(|a, b| cmp_utf16(&a.to_js_string(), &b.to_js_string()));

        out.push(obj(vec![
            ("exoj", s(format!("{who}.{shape}"))),
            ("version", Value::Num(1.0)),
            ("owner", s(who.clone())),
            ("triggerShape", s(shape.clone())),
            ("policy", Value::Arr(policy)),
            (
                "deadband",
                obj(vec![
                    ("expected", Value::Obj(expected)),
                    ("weights", Value::Obj(weights)),
                    ("max", Value::Num(js_round(max * 100.0) / 100.0)),
                ]),
            ),
            (
                "provenance",
                obj(vec![
                    ("nights", Value::Arr(nights)),
                    ("occurrences", Value::Num(group.len() as f64)),
                    ("payoff", Value::Num(js_round(mean * 100.0) / 100.0)),
                    ("variance", Value::Num(variance)),
                ]),
            ),
        ]));
    }
    out.sort_by(|a, b| {
        cmp_utf16(
            &a.get("exoj").map(|v| v.to_js_string()).unwrap_or_default(),
            &b.get("exoj").map(|v| v.to_js_string()).unwrap_or_default(),
        )
    });
    out
}

fn strict_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(x), Value::Num(y)) => x == y && !(x.is_nan() || y.is_nan()),
        _ => a == b,
    }
}

// ------------------------------------------------------------------ accounting

/// Token economics: a pure fold over the ledger (exocortex.mjs
/// `tokenEconomics`). Rewind rows are skipped; unwound rows still count
/// exactly as JS counts them (no unwind filtering — reproduced, not fixed).
pub fn token_economics(seq: &Sequencer) -> Value {
    struct Acc {
        thought_tokens: f64,
        full_thought_beats: f64,
        auto_beats: f64,
        breaches: f64,
        reimagines: f64,
        reading_tokens: f64,
        reads: f64,
    }
    impl Acc {
        fn new() -> Self {
            Self {
                thought_tokens: 0.0,
                full_thought_beats: 0.0,
                auto_beats: 0.0,
                breaches: 0.0,
                reimagines: 0.0,
                reading_tokens: 0.0,
                reads: 0.0,
            }
        }
        fn to_value(&self, total: f64, auto_share: f64) -> Value {
            obj(vec![
                ("thought_tokens", Value::Num(self.thought_tokens)),
                ("full_thought_beats", Value::Num(self.full_thought_beats)),
                ("auto_beats", Value::Num(self.auto_beats)),
                ("breaches", Value::Num(self.breaches)),
                ("reimagines", Value::Num(self.reimagines)),
                ("reading_tokens", Value::Num(self.reading_tokens)),
                ("reads", Value::Num(self.reads)),
                ("total_tokens", Value::Num(total)),
                ("auto_share", Value::Num(auto_share)),
            ])
        }
    }
    let zero = Value::Num(0.0);
    let mut nights: Vec<(String, Acc)> = Vec::new();
    for row in &seq.ops {
        if row.op == "rewind" {
            continue;
        }
        let p = &row.payload;
        let night_v = def(p.get("night"), &Value::Num(1.0)).clone();
        let key = night_v_to_key(&night_v);
        if !nights.iter().any(|(k, _)| *k == key) {
            nights.push((key.clone(), Acc::new()));
        }
        let acc = &mut nights.iter_mut().find(|(k, _)| *k == key).unwrap().1;
        let tokens = def(p.get("tokens"), &zero).to_number();
        match row.op.as_str() {
            "thought" => {
                acc.full_thought_beats += 1.0;
                acc.thought_tokens += tokens;
            }
            "exoj.run" => acc.auto_beats += 1.0,
            "exoj.breach" => acc.breaches += 1.0,
            "exoj.reimagine" => {
                acc.reimagines += 1.0;
                acc.thought_tokens += tokens;
            }
            "read" => {
                acc.reads += 1.0;
                acc.reading_tokens += tokens;
            }
            _ => {}
        }
    }
    // JS object property order: canonical numeric keys first, ascending.
    let keyed: Vec<(String, bool, f64)> = nights
        .iter()
        .map(|(k, _)| {
            let num = canonical_index(k);
            (k.clone(), num.is_some(), num.unwrap_or(0.0))
        })
        .collect();
    let nums: Vec<(usize, f64)> = keyed
        .iter()
        .enumerate()
        .filter_map(|(i, (_, is_num, v))| if *is_num { Some((i, *v)) } else { None })
        .collect();
    let mut order: Vec<usize> = Vec::new();
    let mut nums_sorted = nums;
    nums_sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    order.extend(nums_sorted.iter().map(|(i, _)| *i));
    order.extend(
        keyed
            .iter()
            .enumerate()
            .filter(|(_, (_, is_num, _))| !*is_num)
            .map(|(i, _)| i),
    );
    let mut pairs: Vec<(String, Value)> = Vec::new();
    for i in order {
        let (k, acc) = &nights[i];
        let total = acc.thought_tokens + acc.reading_tokens;
        let auto_share =
            js_round(acc.auto_beats / js_max(1.0, acc.auto_beats + acc.full_thought_beats) * 100.0)
                / 100.0;
        pairs.push((k.clone(), acc.to_value(total, auto_share)));
    }
    Value::Obj(pairs)
}

/// canonical numeric key like JS array-index property ordering
fn canonical_index(k: &str) -> Option<f64> {
    let v = number_from_str(k);
    if !v.is_nan() && v >= 0.0 && v <= (2.0f64.powi(53) - 1.0) && v == v.floor() {
        // must round-trip: "01" is not canonical, "1e2" is not canonical
        if js_number(v)? == k {
            return Some(v);
        }
    }
    None
}

fn night_v_to_key(v: &Value) -> String {
    match v {
        Value::Num(x) => js_number(*x).unwrap_or_else(|| "NaN".into()),
        other => other.to_js_string(),
    }
}

// ------------------------------------------------------- ledger-backed wrapper

/// Ops land on the vendored sequencer so rewinds keep scars and dice
/// re-derive — the exocortex.mjs `ExocortexTable`.
pub struct ExocortexTable {
    pub seq: Sequencer,
}

impl ExocortexTable {
    pub fn new(name: &str) -> Self {
        let mut seq = Sequencer::new();
        seq.append("init", obj(vec![("name", s(name))]), false);
        Self { seq }
    }
    pub fn from_ops(ops: Vec<Op>) -> Self {
        Self {
            seq: Sequencer { ops },
        }
    }

    pub fn strategy(
        &mut self,
        who: &str,
        shape: &str,
        move_: &str,
        payoff: f64,
        scene: Value,
        night: f64,
    ) -> Op {
        self.seq.append(
            "strategy",
            obj(vec![
                ("who", s(who)),
                ("shape", s(shape)),
                ("move", s(move_)),
                ("payoff", Value::Num(payoff)),
                ("scene", scene),
                ("night", Value::Num(night)),
            ]),
            false,
        )
    }
    pub fn compile(&mut self, exoj: &Value) -> Op {
        self.seq
            .append("exoj.compile", obj(vec![("exoj", exoj.clone())]), false)
    }
    /// Err carries the JS message (DEADBAND_WOULD_BREACH ... d=..., / NO_POLICY_COVERAGE ...).
    pub fn run(&mut self, exoj: &Value, state: &Value, night: f64) -> Result<Value, String> {
        let v = deadband_verdict(exoj, state);
        let d = v
            .get("divergence")
            .and_then(|x| x.as_f64())
            .unwrap_or(f64::NAN);
        let breach = matches!(v.get("breach"), Some(Value::Bool(true)));
        let name = exoj
            .get("exoj")
            .map(|x| x.to_js_string())
            .unwrap_or_default();
        if breach {
            return Err(format!(
                "DEADBAND_WOULD_BREACH {name} d={}",
                js_to_fixed(d, 3)
            ));
        }
        let move_ = match auto_move(exoj, state) {
            Some(m) => m,
            None => return Err(format!("NO_POLICY_COVERAGE {name}")),
        };
        self.seq.append(
            "exoj.run",
            obj(vec![
                ("exoj", s(name.clone())),
                (
                    "version",
                    exoj.get("version").cloned().unwrap_or(Value::Undefined),
                ),
                ("move", move_.clone()),
                ("divergence", Value::Num(js_round(d * 1000.0) / 1000.0)),
                ("night", Value::Num(night)),
            ]),
            false,
        );
        Ok(obj(vec![("move", move_), ("divergence", Value::Num(d))]))
    }
    pub fn breach(&mut self, exoj: &Value, state: &Value, cause: &str, night: f64) -> Op {
        let v = deadband_verdict(exoj, state);
        let d = v
            .get("divergence")
            .and_then(|x| x.as_f64())
            .unwrap_or(f64::NAN);
        self.seq.append(
            "exoj.breach",
            obj(vec![
                (
                    "exoj",
                    exoj.get("exoj").cloned().unwrap_or(Value::Undefined),
                ),
                (
                    "version",
                    exoj.get("version").cloned().unwrap_or(Value::Undefined),
                ),
                ("divergence", Value::Num(js_round(d * 1000.0) / 1000.0)),
                (
                    "max",
                    exoj.get("deadband")
                        .and_then(|db| db.get("max"))
                        .cloned()
                        .unwrap_or(Value::Undefined),
                ),
                ("cause", s(cause)),
                ("state", state.clone()),
                ("night", Value::Num(night)),
            ]),
            true,
        )
    }
    pub fn reimagine(
        &mut self,
        exoj: &Value,
        new_exoj: &Value,
        tokens: f64,
        note: &str,
        night: f64,
    ) -> Op {
        self.seq.append(
            "exoj.reimagine",
            obj(vec![
                (
                    "exoj",
                    exoj.get("exoj").cloned().unwrap_or(Value::Undefined),
                ),
                (
                    "from_version",
                    exoj.get("version").cloned().unwrap_or(Value::Undefined),
                ),
                (
                    "to_version",
                    new_exoj.get("version").cloned().unwrap_or(Value::Undefined),
                ),
                ("tokens", Value::Num(tokens)),
                ("note", s(note)),
                ("night", Value::Num(night)),
                ("next", new_exoj.clone()),
            ]),
            false,
        )
    }
    pub fn retire(&mut self, exoj: &Value, why: &str, night: f64) -> Op {
        self.seq.append(
            "exoj.retire",
            obj(vec![
                (
                    "exoj",
                    exoj.get("exoj").cloned().unwrap_or(Value::Undefined),
                ),
                (
                    "version",
                    exoj.get("version").cloned().unwrap_or(Value::Undefined),
                ),
                ("why", s(why)),
                ("night", Value::Num(night)),
            ]),
            false,
        )
    }
    /// The handoff law: same ExoJ, new keeper; provenance receipted.
    pub fn handoff(&mut self, exoj: &Value, new_owner: &str, why: &str, night: f64) -> Value {
        let mut next = exoj
            .deep_copy_json()
            .expect("exoj round-trips through JSON");
        let old_owner = exoj.get("owner").cloned().unwrap_or(Value::Undefined);
        next.set("owner", s(new_owner));
        let mut prov = next
            .get("provenance")
            .cloned()
            .unwrap_or_else(|| obj(vec![]));
        prov.set("handed_from", old_owner.clone());
        prov.set("handed_at_night", Value::Num(night));
        next.set("provenance", prov);
        self.seq.append(
            "exoj.handoff",
            obj(vec![
                (
                    "exoj",
                    exoj.get("exoj").cloned().unwrap_or(Value::Undefined),
                ),
                (
                    "version",
                    exoj.get("version").cloned().unwrap_or(Value::Undefined),
                ),
                ("from", old_owner),
                ("to", s(new_owner)),
                ("why", s(why)),
                ("night", Value::Num(night)),
            ]),
            false,
        );
        self.seq
            .append("exoj.compile", obj(vec![("exoj", next.clone())]), false);
        next
    }
    pub fn thought(&mut self, who: &str, beat: &str, tokens: f64, night: f64, note: &str) -> Op {
        self.seq.append(
            "thought",
            obj(vec![
                ("who", s(who)),
                ("beat", s(beat)),
                ("tokens", Value::Num(tokens)),
                ("night", Value::Num(night)),
                ("note", s(note)),
            ]),
            false,
        )
    }
    pub fn read(&mut self, who: &str, target: &str, tokens: f64, night: f64, note: &str) -> Op {
        self.seq.append(
            "read",
            obj(vec![
                ("who", s(who)),
                ("target", s(target)),
                ("tokens", Value::Num(tokens)),
                ("night", Value::Num(night)),
                ("note", s(note)),
            ]),
            false,
        )
    }
    pub fn set(&mut self, dial: &str, to: f64, why: &str) -> Op {
        self.seq.append(
            "set",
            obj(vec![
                ("dial", s(dial)),
                ("to", Value::Num(to)),
                ("why", s(why)),
            ]),
            false,
        )
    }
    pub fn say(&mut self, who: &str, text: &str) -> Op {
        self.seq
            .append("say", obj(vec![("who", s(who)), ("text", s(text))]), false)
    }
    pub fn scar(&mut self, who: &str, text: &str) -> Op {
        self.seq
            .append("scar", obj(vec![("who", s(who)), ("text", s(text))]), true)
    }
    pub fn scene_enter(&mut self, name: &str) -> Op {
        self.seq
            .append("scene.enter", obj(vec![("name", s(name))]), false)
    }
    pub fn scene_leave(&mut self) -> Op {
        self.seq.append("scene.leave", obj(vec![]), false)
    }
    pub fn rewind(&mut self, to: f64, note: &str) -> Result<Op, SeqError> {
        self.seq.rewind(to, note)
    }
    pub fn verify(&self) -> Value {
        self.seq.verify()
    }
    /// Live ExoJs = latest compile per name (rewind-aware), minus retired,
    /// version advanced by re-imagines (`next` carries the new form).
    pub fn live_exojs(&self, k: f64) -> Vec<Value> {
        let index = self.seq.unwind_index(k);
        let mut latest: Vec<(String, Value)> = Vec::new();
        let mut retired: Vec<String> = Vec::new();
        for row in &self.seq.ops {
            if row.seq > k {
                break;
            }
            if row.op != "rewind" && Sequencer::unwound_at(&index, row.seq as u32) {
                continue;
            }
            let p = &row.payload;
            match row.op.as_str() {
                "exoj.compile" => {
                    if let Some(e) = p.get("exoj") {
                        let name = e.get("exoj").map(|v| v.to_js_string()).unwrap_or_default();
                        set_entry(&mut latest, name, e.clone());
                    }
                }
                "exoj.reimagine" => {
                    let next = p.get("next");
                    if next
                        .map(|v| !matches!(v, Value::Undefined | Value::Null))
                        .unwrap_or(false)
                    {
                        let name = p.get("exoj").map(|v| v.to_js_string()).unwrap_or_default();
                        set_entry(&mut latest, name, next.unwrap().clone());
                    }
                }
                "exoj.retire" => {
                    let name = p.get("exoj").map(|v| v.to_js_string()).unwrap_or_default();
                    if !retired.contains(&name) {
                        retired.push(name);
                    }
                }
                _ => {}
            }
        }
        let mut out: Vec<Value> = latest
            .into_iter()
            .filter(|(n, _)| !retired.contains(n))
            .map(|(_, e)| e)
            .collect();
        out.sort_by(|a, b| {
            cmp_utf16(
                &a.get("exoj").map(|v| v.to_js_string()).unwrap_or_default(),
                &b.get("exoj").map(|v| v.to_js_string()).unwrap_or_default(),
            )
        });
        out
    }
}

fn set_entry(v: &mut Vec<(String, Value)>, key: String, val: Value) {
    if let Some(e) = v.iter_mut().find(|(k, _)| *k == key) {
        e.1 = val;
    } else {
        v.push((key, val));
    }
}
