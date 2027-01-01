//! The vendored erised-sequencer ledger (engine.mjs) — rewindable TTRPG chain.
//!
//! Chain law: `tip = sha256(`${seq}|${op}|${canon(payload)}|${prev}|${sticky}`)`,
//! genesis `"genesis"`, canon = crate::canon (JSON.stringify with the sorted
//! top-level key list as a recursive PropertyList — the erised dialect).
//!
//! `unwound_at` is an interval index (QB6 §4: rewinds mark [to+1, rseq-1]),
//! proven equivalent to the JS O(ops^2) scan in tests/rewind_equivalence.

use crate::canon::{top_level_canon, top_level_canon_into};
use crate::hmac::hmac_sha256_hex;
use crate::jsnum::js_number_into;
use crate::json::{number_from_str, obj, s, Value};
use crate::rng::mulberry32;
use crate::sha256::{sha256_hex, sha256_hex_str};
use std::cell::RefCell;

/// engine.mjs genesis sentinel.
pub const GENESIS: &str = "genesis";

/// Lowercase hex sha256 of a string — engine.mjs `sha`.
pub fn sha(s: &str) -> String {
    sha256_hex_str(s)
}

/// Vertex counts of the platonic table.
pub fn solid_sides(solid: &str) -> Option<u32> {
    match solid {
        "d4" => Some(4),
        "d6" => Some(6),
        "d8" => Some(8),
        "d10" => Some(10),
        "d12" => Some(12),
        "d20" => Some(20),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SeqError {
    /// platonicRoll on an unknown solid.
    BadSolid,
    /// rewind(to) outside [0, ops.len()].
    RewindOutOfRange,
}

impl std::fmt::Display for SeqError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SeqError::BadSolid => write!(f, "BAD_SOLID"),
            SeqError::RewindOutOfRange => write!(f, "REWIND_OUT_OF_RANGE"),
        }
    }
}
impl std::error::Error for SeqError {}

#[derive(Clone, Debug)]
pub struct Roll {
    pub solid: String,
    pub sides: u32,
    pub rolls: Vec<u32>,
    pub sum: f64,
    /// count of rolls that hit the maximum face (engine.mjs `max`).
    pub max: f64,
    /// 8-hex zero-padded seed.
    pub seed_hex: String,
}

impl Roll {
    /// The JS `r` object exactly: {solid, sides, rolls, sum, max, seed}.
    pub fn to_value(&self) -> Value {
        obj(vec![
            ("solid", s(self.solid.clone())),
            ("sides", n_f64(self.sides as f64)),
            (
                "rolls",
                Value::Arr(self.rolls.iter().map(|r| n_f64(*r as f64)).collect()),
            ),
            ("sum", n_f64(self.sum)),
            ("max", n_f64(self.max)),
            ("seed", s(self.seed_hex.clone())),
        ])
    }
}

fn n_f64(x: f64) -> Value {
    Value::Num(x)
}

/// engine.mjs platonicRoll: seed = parseInt(sha(seedMaterial|solid|n).slice(0,8),
/// 16) >>> 0, then mulberry32 draws, `1 + floor(rng()*sides)` per roll.
pub fn platonic_roll(solid: &str, n: u32, seed_material: &str) -> Result<Roll, SeqError> {
    let sides = solid_sides(solid).ok_or(SeqError::BadSolid)?;
    let h = sha(&format!("{seed_material}|{solid}|{n}"));
    let seed = u32::from_str_radix(&h[..8], 16).map_err(|_| SeqError::BadSolid)?;
    let mut rng = mulberry32(seed);
    let mut rolls = Vec::with_capacity(n as usize);
    let mut sum = 0.0f64;
    let mut max = 0.0f64;
    for _ in 0..n {
        let r = 1 + (rng.next_f64() * sides as f64).floor() as u32;
        sum += r as f64;
        if r == sides {
            max += 1.0;
        }
        rolls.push(r);
    }
    Ok(Roll {
        solid: solid.to_string(),
        sides,
        rolls,
        sum,
        max,
        seed_hex: format!("{seed:08x}"),
    })
}

/// One ledger row. Loaded rows keep the stored `sticky`/`seq` verbatim so
/// verify re-hashes exactly what JS hashed.
#[derive(Clone, Debug)]
pub struct Op {
    pub seq: f64,
    pub op: String,
    pub payload: Value,
    pub sticky: Value,
    pub prev: String,
    pub tip: String,
}

impl Op {
    /// JS insertion order: {seq, op, payload, sticky, prev, tip} (tip added
    /// last in append()).
    pub fn to_value(&self) -> Value {
        obj(vec![
            ("seq", n_f64(self.seq)),
            ("op", s(self.op.clone())),
            ("payload", self.payload.clone()),
            ("sticky", self.sticky.clone()),
            ("prev", s(self.prev.clone())),
            ("tip", s(self.tip.clone())),
        ])
    }
}

#[derive(Default)]
pub struct Sequencer {
    pub ops: Vec<Op>,
}

thread_local! {
    /// O2: reused row-preimage buffer. TLS keeps `row_tip`'s signature the
    /// engine.mjs shape (callers own no scratch); nothing invoked while the
    /// buffer is borrowed re-enters `row_tip`, so the RefCell never
    /// double-borrows.
    static ROW_PREIMAGE: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Row preimage hash shared by append and verify (single source of truth).
///
/// Byte-identical to the pre-O2
/// `sha(&format!("{}|{}|{}|{}|{}", seq_num, op, canon, prev, sticky))`
/// composition — proven by tests/o2_row_tip_equivalence.rs (BOTH old paths
/// embedded there as reference: the old sha mechanics and the old format!
/// composition, compared over 2048 fuzzed rows + a 300-row chain).
pub fn row_tip(seq: f64, op: &str, payload: &Value, prev: &str, sticky: &Value) -> String {
    ROW_PREIMAGE.with(|cell| {
        let mut buf = cell.borrow_mut();
        buf.clear();
        if !js_number_into(&mut buf, seq) {
            buf.push_str("NaN"); // old seq_num: js_number(x).unwrap_or("NaN")
        }
        buf.push('|');
        buf.push_str(op);
        buf.push('|');
        top_level_canon_into(payload, &mut buf);
        buf.push('|');
        buf.push_str(prev);
        buf.push('|');
        match sticky {
            // old sticky_str = Value::to_js_string: Bool renders "true"/"false"
            Value::Bool(b) => buf.push_str(if *b { "true" } else { "false" }),
            other => buf.push_str(&other.to_js_string()),
        }
        sha256_hex(buf.as_bytes())
    })
}

impl Sequencer {
    pub fn new() -> Self {
        Sequencer { ops: Vec::new() }
    }

    /// engine.mjs append(op, payload, opts={sticky}).
    pub fn append(&mut self, op: &str, payload: Value, sticky: bool) -> Op {
        let seq = self.ops.len() as f64 + 1.0;
        // O2: borrow the previous tip (no 64-byte String clone per append);
        // the owned copy is made once, for the stored row.
        let prev: &str = self.ops.last().map(|o| o.tip.as_str()).unwrap_or(GENESIS);
        let sticky_v = Value::Bool(sticky);
        let tip = row_tip(seq, op, &payload, prev, &sticky_v);
        let row = Op {
            seq,
            op: op.to_string(),
            payload,
            sticky: sticky_v,
            prev: prev.to_string(),
            tip,
        };
        self.ops.push(row.clone());
        row
    }

    /// engine.mjs roll: seed material `${prev}|${seq}`; payload {...r, why}.
    pub fn roll(&mut self, solid: &str, n: u32, why: &str) -> Result<Roll, SeqError> {
        let prev = self
            .ops
            .last()
            .map(|o| o.tip.clone())
            .unwrap_or_else(|| GENESIS.to_string());
        let seq = self.ops.len() as f64 + 1.0;
        let r = platonic_roll(solid, n, &format!("{prev}|{seq}"))?;
        let mut payload = match r.to_value() {
            Value::Obj(pairs) => pairs,
            _ => unreachable!(),
        };
        payload.push(("why".to_string(), s(why)));
        self.append("roll", Value::Obj(payload), false);
        Ok(r)
    }

    /// Rewind interval index for fold-at-k: integer seqs strictly inside some
    /// rewind (to, rewind_seq) with rewind_seq <= k, merged + sorted.
    pub fn unwind_index(&self, k: f64) -> Vec<(u32, u32)> {
        let mut intervals: Vec<(u32, u32)> = Vec::new();
        for r in &self.ops {
            if r.seq > k {
                break;
            }
            if r.op != "rewind" {
                continue;
            }
            let to = match r.payload.get("to") {
                Some(Value::Num(x)) => *x,
                Some(Value::Str(t)) => number_from_str(t),
                _ => continue, // undefined < x is false in JS -> no interval
            };
            let rseq = r.seq;
            // JS NaN semantics: undefined comparisons are false -> skip
            if to.partial_cmp(&rseq) != Some(std::cmp::Ordering::Less) {
                continue;
            }
            let lo = (to.floor() + 1.0).max(1.0) as u32; // smallest integer > to
            let hi = if rseq.fract() == 0.0 {
                (rseq as u32).saturating_sub(1) // strict upper bound: rseq - 1
            } else {
                rseq.floor().max(0.0) as u32 // largest integer < rseq
            };
            if lo <= hi {
                intervals.push((lo, hi));
            }
        }
        intervals.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::new();
        for (lo, hi) in intervals {
            if let Some(last) = merged.last_mut() {
                if lo <= last.1.saturating_add(1) {
                    last.1 = last.1.max(hi);
                    continue;
                }
            }
            merged.push((lo, hi));
        }
        merged
    }

    /// Binary-search membership in a merged interval list.
    pub fn unwound_at(index: &[(u32, u32)], seq: u32) -> bool {
        index
            .binary_search_by(|(lo, hi)| {
                if seq < *lo {
                    std::cmp::Ordering::Greater
                } else if seq > *hi {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .is_ok()
    }

    /// Faithful re-run of the JS scan (used only for equivalence tests).
    pub fn unwound_at_scan(&self, k: f64, row_seq: f64) -> bool {
        self.ops.iter().any(|r| {
            r.seq <= k
                && r.op == "rewind"
                && match r.payload.get("to") {
                    Some(Value::Num(x)) => *x < row_seq,
                    Some(Value::Str(t)) => number_from_str(t) < row_seq,
                    _ => false,
                }
                && row_seq < r.seq
        })
    }

    /// engine.mjs stateAt(k) — fold with sticky survivors through rewinds.
    pub fn state_at(&self, k: f64) -> Value {
        let index = self.unwind_index(k);
        let mut dials: Vec<(String, Value)> = Vec::new();
        let mut ticks: Vec<(String, Value)> = Vec::new();
        let mut scars: Vec<Value> = Vec::new();
        let mut scenes: Vec<Value> = Vec::new();
        let mut said: Vec<Value> = Vec::new();
        let mut rolls: Vec<Value> = Vec::new();
        let mut name: Option<Value> = None;
        for row in &self.ops {
            if row.seq > k {
                break;
            }
            let seq_i = row.seq as u32;
            let gone = row.op != "rewind" && Self::unwound_at(&index, seq_i);
            if gone && !row.sticky.truthy() {
                continue;
            }
            let p = &row.payload;
            match row.op.as_str() {
                "init" => name = Some(p.get("name").cloned().unwrap_or(Value::Undefined)),
                "set" => {
                    let dial = p
                        .get("dial")
                        .map(|v| v.to_js_string())
                        .unwrap_or_else(|| "undefined".into());
                    let to = p.get("to").cloned().unwrap_or(Value::Undefined);
                    if let Some(e) = dials.iter_mut().find(|(k, _)| *k == dial) {
                        e.1 = to;
                    } else {
                        dials.push((dial, to));
                    }
                }
                "say" => said.push(obj(vec![
                    ("seq", n_f64(row.seq)),
                    ("who", p.get("who").cloned().unwrap_or(Value::Undefined)),
                    ("text", p.get("text").cloned().unwrap_or(Value::Undefined)),
                ])),
                "roll" => {
                    // {seq, ...p} — payload pairs follow seq in insertion order
                    let mut pairs = vec![("seq".to_string(), n_f64(row.seq))];
                    if let Value::Obj(pp) = p {
                        pairs.extend(pp.iter().cloned());
                    }
                    rolls.push(Value::Obj(pairs));
                }
                "tick" | "earn" => {
                    let who = p
                        .get("who")
                        .map(|v| v.to_js_string())
                        .unwrap_or_else(|| "undefined".into());
                    let cur = match ticks.iter().find(|(k, _)| *k == who) {
                        Some((_, Value::Num(x))) => *x,
                        Some((_, v)) => v.to_number(),
                        None => 0.0,
                    };
                    let n = p.get("n").map(|v| v.to_number()).unwrap_or(f64::NAN);
                    let v = if row.op == "tick" { cur - n } else { cur + n };
                    if let Some(e) = ticks.iter_mut().find(|(k, _)| *k == who) {
                        e.1 = n_f64(v);
                    } else {
                        ticks.push((who, n_f64(v)));
                    }
                }
                "scar" => scars.push(obj(vec![
                    ("seq", n_f64(row.seq)),
                    ("who", p.get("who").cloned().unwrap_or(Value::Undefined)),
                    ("text", p.get("text").cloned().unwrap_or(Value::Undefined)),
                ])),
                "scene.enter" => scenes.push(p.get("name").cloned().unwrap_or(Value::Undefined)),
                "scene.leave" => {
                    scenes.pop();
                }
                _ => {} // rewind + unknown ops: no direct state
            }
        }
        let mut pairs: Vec<(String, Value)> = vec![
            ("dials".into(), Value::Obj(dials)),
            ("ticks".into(), Value::Obj(ticks)),
            ("scars".into(), Value::Arr(scars)),
            ("scenes".into(), Value::Arr(scenes)),
            ("said".into(), Value::Arr(said)),
            ("rolls".into(), Value::Arr(rolls)),
        ];
        if let Some(nm) = name {
            pairs.push(("name".into(), nm));
        }
        pairs.push(("seq".into(), n_f64(k)));
        Value::Obj(pairs)
    }

    pub fn rewind(&mut self, to: f64, note: &str) -> Result<Op, SeqError> {
        if to < 0.0 || to > self.ops.len() as f64 {
            return Err(SeqError::RewindOutOfRange);
        }
        Ok(self.append(
            "rewind",
            obj(vec![("to", n_f64(to)), ("note", s(note))]),
            false,
        ))
    }

    pub fn tip(&self) -> String {
        self.ops
            .last()
            .map(|o| o.tip.clone())
            .unwrap_or_else(|| GENESIS.to_string())
    }

    /// engine.mjs mint(passphrase): {seq, tip, sig} with sig =
    /// HMAC-SHA256(pass, canon({seq, tip})) hex.
    pub fn mint(&self, passphrase: &str) -> Value {
        let manifest = obj(vec![
            ("seq", n_f64(self.ops.len() as f64)),
            ("tip", s(self.tip())),
        ]);
        let sig = hmac_sha256_hex(passphrase.as_bytes(), top_level_canon(&manifest).as_bytes());
        let mut pairs = match manifest {
            Value::Obj(pairs) => pairs,
            _ => unreachable!(),
        };
        pairs.push(("sig".to_string(), s(sig)));
        Value::Obj(pairs)
    }

    /// engine.mjs Sequencer.verifyCheckpoint(cp, passphrase).
    pub fn verify_checkpoint(cp: &Value, passphrase: &str) -> Value {
        let manifest = obj(vec![
            ("seq", cp.get("seq").cloned().unwrap_or(Value::Undefined)),
            ("tip", cp.get("tip").cloned().unwrap_or(Value::Undefined)),
        ]);
        let want = hmac_sha256_hex(passphrase.as_bytes(), top_level_canon(&manifest).as_bytes());
        let sig_matches = matches!(cp.get("sig"), Some(Value::Str(x)) if *x == want);
        if sig_matches {
            obj(vec![("ok", Value::Bool(true))])
        } else {
            obj(vec![
                ("ok", Value::Bool(false)),
                ("error", s("CHECKPOINT_SIGNATURE_MISMATCH")),
            ])
        }
    }

    /// engine.mjs verify(): full custody walk + receipt re-hash.
    pub fn verify(&self) -> Value {
        let mut prev = GENESIS.to_string();
        for r in &self.ops {
            let want = row_tip(r.seq, &r.op, &r.payload, &prev, &r.sticky);
            if r.prev != prev {
                return obj(vec![
                    ("ok", Value::Bool(false)),
                    ("error", s("CUSTODY_GAP")),
                    ("seq", n_f64(r.seq)),
                ]);
            }
            if r.tip != want {
                return obj(vec![
                    ("ok", Value::Bool(false)),
                    ("error", s("RECEIPT_HASH_MISMATCH")),
                    ("seq", n_f64(r.seq)),
                ]);
            }
            prev = r.tip.clone();
        }
        obj(vec![
            ("ok", Value::Bool(true)),
            ("rows", n_f64(self.ops.len() as f64)),
            ("tip", s(prev)),
        ])
    }

    /// dialHistory(dial, k): earn tally + non-unwound set points.
    pub fn dial_history(&self, dial: &str, k: f64) -> Vec<[f64; 3]> {
        let index = self.unwind_index(k);
        let mut pts = Vec::new();
        let mut earned = 0.0f64;
        for row in &self.ops {
            if row.seq > k {
                break;
            }
            if row.op == "earn" {
                earned += row
                    .payload
                    .get("n")
                    .map(|v| v.to_number())
                    .unwrap_or(f64::NAN);
            }
            if row.op == "set"
                && row.payload.get("dial").map(|v| v.to_js_string()).as_deref() == Some(dial)
                && !Self::unwound_at(&index, row.seq as u32)
            {
                let to = row
                    .payload
                    .get("to")
                    .map(|v| v.to_number())
                    .unwrap_or(f64::NAN);
                pts.push([row.seq, to, earned]);
            }
        }
        pts
    }

    /// Sequencer.gesture — NOTE [unverified]: JS Math.hypot on aarch64 V8 vs
    /// Rust f64::hypot may drift 1 ulp on floats; not on any golden path
    /// (pins have no dials; CLI does not print analytics). Kept for parity of
    /// the API surface only. Integer-valued points reproduce exactly.
    pub fn gesture(pts: &[[f64; 3]]) -> Value {
        if pts.len() < 2 {
            return obj(vec![
                ("arcLength", n_f64(0.0)),
                ("bending", n_f64(0.0)),
                ("twist", n_f64(0.0)),
                ("planarity", n_f64(1.0)),
            ]);
        }
        let hyp3 = |v: &[f64]| {
            // Math.hypot(...v)
            let mut acc = 0.0f64;
            for x in v {
                acc = acc.hypot(*x);
            }
            acc
        };
        let sub: Vec<[f64; 3]> = pts[1..]
            .iter()
            .enumerate()
            .map(|(i, p)| [p[0] - pts[i][0], p[1] - pts[i][1], p[2] - pts[i][2]])
            .collect();
        let mut arc_length = 0.0f64;
        for srow in &sub {
            arc_length += hyp3(srow);
        }
        let mut bending = 0.0f64;
        for i in 1..sub.len() {
            let c =
                sub[i - 1][0] * sub[i][0] + sub[i - 1][1] * sub[i][1] + sub[i - 1][2] * sub[i][2];
            let m = hyp3(&sub[i - 1]) * hyp3(&sub[i]);
            if m > 0.0 {
                bending += 1.0 - c / m;
            }
        }
        let mut twist = 0.0f64;
        if pts.len() >= 4 {
            for i in 3..pts.len() {
                let a = [
                    pts[i - 3][0] - pts[i - 2][0],
                    pts[i - 3][1] - pts[i - 2][1],
                    pts[i - 3][2] - pts[i - 2][2],
                ];
                let b = [
                    pts[i - 2][0] - pts[i - 1][0],
                    pts[i - 2][1] - pts[i - 1][1],
                    pts[i - 2][2] - pts[i - 1][2],
                ];
                let c = [
                    pts[i - 1][0] - pts[i][0],
                    pts[i - 1][1] - pts[i][1],
                    pts[i - 1][2] - pts[i][2],
                ];
                let n1 = [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ];
                let n2 = [
                    b[1] * c[2] - b[2] * c[1],
                    b[2] * c[0] - b[0] * c[2],
                    b[0] * c[1] - b[1] * c[0],
                ];
                let m = hyp3(&n1) * hyp3(&n2);
                if m > 0.0 {
                    twist += 1.0 - (n1[0] * n2[0] + n1[1] * n2[1] + n1[2] * n2[2]) / m;
                }
            }
        }
        let planarity = 1.0 / (1.0 + twist);
        obj(vec![
            ("arcLength", n_f64(arc_length)),
            ("bending", n_f64(bending)),
            ("twist", n_f64(twist)),
            ("planarity", n_f64(planarity)),
        ])
    }

    /// Sequencer.analytics(k). [unverified] gesture floats on non-integer
    /// dials — see gesture().
    pub fn analytics(&self, k: f64) -> Value {
        let mut dials: Vec<String> = Vec::new();
        for row in &self.ops {
            if row.op == "set" && row.seq <= k {
                if let Some(d) = row.payload.get("dial") {
                    let ds = d.to_js_string();
                    if !dials.contains(&ds) {
                        dials.push(ds);
                    }
                }
            }
        }
        let entries = dials
            .iter()
            .map(|d| (d.clone(), Self::gesture(&self.dial_history(d, k))))
            .collect();
        Value::Obj(entries)
    }

    /// Rows <= k as {seq,op,payload,sticky,prev,tip} array.
    pub fn export_ops(&self, k: f64) -> Value {
        Value::Arr(
            self.ops
                .iter()
                .filter(|r| r.seq <= k)
                .map(|r| r.to_value())
                .collect(),
        )
    }

    /// engine.mjs export(): {verify, state, analytics, ops}.
    pub fn export(&self, k: f64) -> Value {
        obj(vec![
            ("verify", self.verify()),
            ("state", self.state_at(k)),
            ("analytics", self.analytics(k)),
            ("ops", self.export_ops(k)),
        ])
    }

    /// Load night-session ops verbatim (JSON.parse fidelity).
    pub fn ops_from_json(v: &Value) -> Result<Vec<Op>, String> {
        let arr = match v {
            Value::Arr(a) => a,
            _ => return Err("ops must be an array".into()),
        };
        let mut out = Vec::with_capacity(arr.len());
        for (i, r) in arr.iter().enumerate() {
            let seq = r
                .get("seq")
                .and_then(|x| x.as_f64())
                .ok_or_else(|| format!("row {i}: missing seq"))?;
            let op = r
                .get("op")
                .and_then(|x| x.as_str())
                .ok_or_else(|| format!("row {i}: missing op"))?
                .to_string();
            let payload = r.get("payload").cloned().unwrap_or(Value::Undefined);
            let sticky = r.get("sticky").cloned().unwrap_or(Value::Undefined);
            let prev = r
                .get("prev")
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string();
            let tip = r
                .get("tip")
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string();
            out.push(Op {
                seq,
                op,
                payload,
                sticky,
                prev,
                tip,
            });
        }
        Ok(out)
    }
}
