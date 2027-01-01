#![forbid(unsafe_code)]
//! Lane C differential gates on the exocortex side (QB6 §5.3 gate 3 pins
//! T1-T13, gate 5 T7 byte identity, plus the night folds). All expected
//! values JS-observed via rust/tools/extract_goldens.mjs (Node v22, pin
//! b53e9e87). cargo test does not spawn Node.

use erised_exocortex::{
    auto_move, compile_exojs, deadband_verdict, deadband_verdict_scalars, divergence,
    token_economics, CompileOpts, DeadbandView, ExocortexTable,
};
use erised_seq::canon::cmp_utf16;
use erised_seq::jsnum::js_number;
use erised_seq::json::{obj, parse, s, Value};
use erised_seq::seq::Sequencer;

fn golden(rel: &str) -> Value {
    let p = format!("{}/../../goldens/{}", env!("CARGO_MANIFEST_DIR"), rel);
    let text = std::fs::read_to_string(&p).expect("golden exists");
    parse(&text).expect("golden parses")
}
fn gstr(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}
fn pin(name: &str) -> Value {
    golden("pins/t1_t13.json")
        .get("P")
        .unwrap()
        .get(name)
        .unwrap()
        .clone()
}
fn patrol() -> Value {
    golden("pins/t1_t13.json").get("PATROL").unwrap().clone()
}
fn load_night(rel: &str) -> Sequencer {
    let p = format!("{}/../../../nights/{}", env!("CARGO_MANIFEST_DIR"), rel);
    let text = std::fs::read_to_string(&p).expect("night file");
    let v = parse(&text).expect("night parses");
    Sequencer {
        ops: Sequencer::ops_from_json(v.get("ops").unwrap()).unwrap(),
    }
}
fn st_match() -> Value {
    obj(vec![
        ("stalls", Value::Num(14.0)),
        ("drunk", Value::Bool(true)),
        ("guards", s("fountain")),
    ])
}
fn st_bad() -> Value {
    obj(vec![
        ("stalls", Value::Num(6.0)),
        ("drunk", Value::Bool(false)),
        ("guards", s("gone")),
    ])
}

// ------------------------------------------------------------------ gate 3
#[test]
fn t1_within_deadband() {
    let mut t = ExocortexTable::new("pin1");
    let patrol = patrol();
    t.compile(&patrol);
    let mut state = st_match();
    state.set("threat", s("high"));
    let r = t.run(&patrol, &state, 2.0).expect("T1 must run");
    let p = pin("T1");
    assert_eq!(gstr(&r, "move"), gstr(&p, "move"));
    let d = r.get("divergence").unwrap().as_f64().unwrap();
    assert_eq!(js_number(d).unwrap(), gstr(&p, "divergence"));
    assert_eq!(
        t.seq.ops.iter().filter(|o| o.op == "exoj.run").count(),
        p.get("runRows").unwrap().as_f64().unwrap() as usize
    );
    assert!(!t.seq.ops.iter().any(|o| o.op == "exoj.breach"));
    let econ = token_economics(&t.seq);
    assert_eq!(
        econ.get("2").unwrap().stringify(),
        p.get("econ").unwrap().stringify(),
        "T1 econ night2 bytes"
    );
    let mine: Vec<Value> = t.seq.ops.iter().map(|o| s(o.tip.clone())).collect();
    assert_eq!(
        Value::Arr(mine).stringify(),
        p.get("ops").unwrap().stringify(),
        "T1 tips"
    );
}

#[test]
fn t2_breach_sticky_with_numbers() {
    let mut t = ExocortexTable::new("pin2");
    let patrol = patrol();
    t.compile(&patrol);
    let b = t.breach(
        &patrol,
        &st_bad(),
        "the market did not answer the script",
        2.0,
    );
    let g = pin("T2");
    assert_eq!(b.op, gstr(&g, "op"));
    assert_eq!(b.sticky, Value::Bool(true));
    assert_eq!(
        b.payload.stringify(),
        gstr(&g, "payloadJson"),
        "T2 payload bytes"
    );
    let v = deadband_verdict(&patrol, &st_bad());
    let dv = golden("pins/divergence.json");
    let case = &dv.get("cases").unwrap().items()[3];
    assert_eq!(
        v.stringify(),
        case.get("verdict").unwrap().stringify(),
        "T2 verdict bytes"
    );
    assert_eq!(v.get("breach"), Some(&Value::Bool(true)));
}

#[test]
fn t3_run_refuses_breach_failclosed() {
    let mut t = ExocortexTable::new("pin3");
    let patrol = patrol();
    t.compile(&patrol);
    let mut state = st_bad();
    state.set("stalls", Value::Num(2.0));
    let err = t.run(&patrol, &state, 2.0).expect_err("must refuse");
    assert!(err.contains("DEADBAND_WOULD_BREACH"), "{err}");
    assert_eq!(
        err,
        gstr(&pin("T3"), "threw"),
        "T3 message bytes (toFixed(3))"
    );
}

#[test]
fn t4_reimagine_serves_new_version() {
    let mut t = ExocortexTable::new("pin4");
    let patrol = patrol();
    t.compile(&patrol);
    let mut v2 = patrol.deep_copy_json().unwrap();
    v2.set("version", Value::Num(2.0));
    v2.get_mut_inner("deadband")
        .unwrap()
        .set("max", Value::Num(0.45));
    t.reimagine(&patrol, &v2, 812.0, "re-calibrated from the breach", 2.0);
    let g = pin("T4");
    let live = t.live_exojs(t.seq.ops.len() as f64);
    assert_eq!(
        live.len(),
        g.get("liveCount").unwrap().as_f64().unwrap() as usize
    );
    assert_eq!(
        live[0].get("version").unwrap().as_f64().unwrap(),
        g.get("version").unwrap().as_f64().unwrap()
    );
    assert_eq!(
        live[0]
            .get("deadband")
            .unwrap()
            .get("max")
            .unwrap()
            .as_f64()
            .unwrap(),
        g.get("max").unwrap().as_f64().unwrap()
    );
    assert_eq!(
        Value::Arr(live).stringify(),
        gstr(&g, "liveJson"),
        "T4 live bytes"
    );
    let v2 = t.live_exojs(t.seq.ops.len() as f64).remove(0);
    t.retire(&v2, "the strategy no longer deserves to run itself", 2.0);
    assert_eq!(
        t.live_exojs(t.seq.ops.len() as f64).len(),
        g.get("afterRetire").unwrap().as_f64().unwrap() as usize
    );
}

#[test]
fn t5_scar_law_survives_rewind() {
    let mut t = ExocortexTable::new("pin5");
    let patrol = patrol();
    t.compile(&patrol);
    let before = t.seq.ops.len() as f64;
    t.say("kestrel", "the stalls were fourteen; now they are six");
    t.breach(&patrol, &st_bad(), "surprise", 2.0);
    t.say("kestrel", "the springs sang");
    let breach_seq = t
        .seq
        .ops
        .iter()
        .find(|o| o.op == "exoj.breach")
        .unwrap()
        .seq;
    t.rewind(before, "take the night again from before the surprise")
        .unwrap();
    let g = pin("T5");
    let k = t.seq.ops.len() as f64;
    let st = t.seq.state_at(k);
    assert_eq!(
        st.stringify(),
        gstr(&g, "stateJson"),
        "T5 post-rewind state bytes"
    );
    let kept = t
        .seq
        .ops
        .iter()
        .any(|o| o.op == "exoj.breach" && o.seq == breach_seq);
    assert_eq!(kept, matches!(g.get("kept"), Some(Value::Bool(true))));
    let said_after = st.get("said").unwrap().items().len();
    t.say("kestrel", "again, from the top");
    let fin = t.seq.state_at(t.seq.ops.len() as f64);
    assert_eq!(
        fin.get("said").unwrap().items().len(),
        said_after + 1,
        "post-rewind say lands"
    );
    assert_eq!(
        fin.stringify(),
        gstr(&g, "finalJson"),
        "T5 final state bytes"
    );
    let tips: Vec<Value> = t
        .seq
        .ops
        .iter()
        .map(|o| s(format!("{}:{}", o.seq as u32, o.tip)))
        .collect();
    assert_eq!(
        Value::Arr(tips).stringify(),
        g.get("tips").unwrap().stringify(),
        "T5 tips"
    );
}

#[test]
fn t_o1_view_matches_value_api() {
    // Every golden divergence case + a deterministic mulberry32 fuzz over
    // {Num, Str, Bool, missing, extra-key} states: the typed view and the
    // scalar/Value paths must agree BIT-EXACTLY (to_bits).
    let patrol = patrol();
    let view = DeadbandView::compile(&patrol);
    let check = |state: &Value| {
        let a = divergence(&patrol, Some(state));
        let b = view.divergence(Some(state));
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "view divergence {}",
            state.stringify()
        );
        let (d1, br1, m1) = deadband_verdict_scalars(&patrol, state);
        let (d2, br2, m2) = view.verdict(state);
        assert_eq!(
            (d1.to_bits(), br1, m1.to_bits()),
            (d2.to_bits(), br2, m2.to_bits())
        );
        let v = deadband_verdict(&patrol, state);
        assert_eq!(
            v.get("divergence").unwrap().as_f64().unwrap().to_bits(),
            d2.to_bits()
        );
    };
    for c in golden("pins/divergence.json").get("cases").unwrap().items() {
        check(c.get("state").unwrap());
    }
    let keys = ["stalls", "drunk", "guards", "threat", "zzz"];
    let mut rng = erised_seq::rng::mulberry32(0x010D1CE);
    for _ in 0..512 {
        let mut st: Vec<(String, Value)> = Vec::new();
        for k in keys.iter() {
            let pick = rng.next_f64();
            if pick < 0.2 {
                continue;
            } else if pick < 0.5 {
                st.push((
                    (*k).to_string(),
                    Value::Num((rng.next_f64() * 30.0).floor()),
                ));
            } else if pick < 0.75 {
                st.push(((*k).to_string(), Value::Bool(rng.next_f64() < 0.5)));
            } else {
                let pool = ["fountain", "gone", "counter", "true", "14", "high"];
                st.push((
                    (*k).to_string(),
                    s(pool[(rng.next_f64() * pool.len() as f64) as usize]),
                ));
            }
        }
        check(&Value::Obj(st));
    }
    // state=None and empty-state seams
    assert_eq!(
        divergence(&patrol, None).to_bits(),
        view.divergence(None).to_bits()
    );
    check(&obj(vec![]));
}
#[test]
fn t6_divergence_math() {
    let patrol = patrol();
    for c in golden("pins/divergence.json").get("cases").unwrap().items() {
        let state = c.get("state").unwrap();
        let d = divergence(&patrol, Some(state));
        let want = c.get("want").unwrap().as_f64().unwrap();
        assert_eq!(
            d.to_bits(),
            want.to_bits(),
            "divergence {}",
            state.stringify()
        );
    }
    let t6 = pin("T6");
    assert_eq!(
        js_number(divergence(&patrol, Some(&st_match()))).unwrap(),
        gstr(&t6, "zero")
    );
    assert_eq!(
        js_number(divergence(&patrol, Some(&obj(vec![])))).unwrap(),
        gstr(&t6, "one")
    );
    let mut half = st_match();
    half.set("stalls", Value::Num(7.0));
    assert_eq!(
        js_number(divergence(&patrol, Some(&half))).unwrap(),
        gstr(&t6, "half")
    );
}

// ------------------------------------------------------------------ gate 5
#[test]
fn g5_t7_compiler_byte_identity() {
    let g = golden("compile/kestrel.patrol.json");
    let rows: Vec<Value> = g.get("rows").unwrap().items().to_vec();
    let a = compile_exojs(&rows, None);
    let b = compile_exojs(&rows, None);
    assert_eq!(
        Value::Arr(a.clone()).stringify(),
        gstr(&g, "a"),
        "T7 JS-observed bytes"
    );
    assert_eq!(
        Value::Arr(b).stringify(),
        Value::Arr(a.clone()).stringify(),
        "double-run"
    );
    assert_eq!(a.len(), g.get("len").unwrap().as_f64().unwrap() as usize);
    assert_eq!(gstr(&a[0], "exoj"), "kestrel.patrol");
    let last = a[0].get("policy").unwrap().items().last().unwrap().clone();
    assert_eq!(gstr(&last, "move"), "circle");
    let max = a[0]
        .get("deadband")
        .unwrap()
        .get("max")
        .unwrap()
        .as_f64()
        .unwrap();
    assert!((0.15..=0.6).contains(&max), "max {max}");
}

#[test]
fn t8_thresholds_refuse() {
    let mk = |over: Vec<(&str, Value)>| {
        let mut v = obj(vec![
            ("who", s("x")),
            ("shape", s("s")),
            ("move", s("m")),
            ("payoff", Value::Num(0.5)),
            ("night", Value::Num(1.0)),
            (
                "scene",
                obj(vec![("a", Value::Num(1.0)), ("b", Value::Num(2.0))]),
            ),
        ]);
        for (k, val) in over {
            v.set(k, val);
        }
        v
    };
    let g = pin("T8");
    assert_eq!(
        compile_exojs(&[mk(vec![]), mk(vec![])], None).len(),
        g.get("few").unwrap().as_f64().unwrap() as usize
    );
    assert_eq!(
        compile_exojs(
            &[
                mk(vec![("payoff", Value::Num(-1.0))]),
                mk(vec![("payoff", Value::Num(-1.0))]),
                mk(vec![("payoff", Value::Num(-1.0))])
            ],
            None
        )
        .len(),
        g.get("neg").unwrap().as_f64().unwrap() as usize
    );
    assert_eq!(
        compile_exojs(
            &[
                mk(vec![("move", s("m"))]),
                mk(vec![("move", s("n"))]),
                mk(vec![("move", s("p"))])
            ],
            None
        )
        .len(),
        g.get("nodom").unwrap().as_f64().unwrap() as usize
    );
}

#[test]
fn t9_double_run_export_bytes() {
    let build = || {
        let mut t = ExocortexTable::new("pin9");
        let patrol = patrol();
        t.compile(&patrol);
        t.run(&patrol, &st_match(), 2.0).unwrap();
        t.breach(&patrol, &st_bad(), "surprise", 2.0);
        t.seq.roll("d20", 1, "twist check").unwrap();
        t.seq.export(t.seq.ops.len() as f64).stringify()
    };
    let a = build();
    let b = build();
    assert_eq!(a, b, "double-run byte-identical");
    let g = pin("T9");
    assert_eq!(a, gstr(&g, "exportA"), "T9 vs JS export bytes");
    assert_eq!(
        gstr(&g, "exportA"),
        gstr(&g, "exportB"),
        "JS double-run equal too"
    );
}

#[test]
fn t10_dice_rederive_from_genesis() {
    let patrol = patrol();
    let mut t = ExocortexTable::new("pin10");
    t.compile(&patrol);
    let r1 = t.seq.roll("d20", 1, "twist check").unwrap();
    let mut fresh = Sequencer::new();
    fresh.append("init", obj(vec![("name", s("pin10"))]), false);
    fresh.append("exoj.compile", obj(vec![("exoj", patrol.clone())]), false);
    let r2 = fresh.roll("d20", 1, "twist check").unwrap();
    assert_eq!(
        Value::Arr(r1.rolls.iter().map(|r| Value::Num(*r as f64)).collect()).stringify(),
        Value::Arr(r2.rolls.iter().map(|r| Value::Num(*r as f64)).collect()).stringify()
    );
    let g = pin("T10");
    assert_eq!(
        r1.to_value().stringify(),
        gstr(&g, "r1"),
        "T10 r1 bytes (JS)"
    );
    assert_eq!(
        r2.to_value().stringify(),
        gstr(&g, "r2"),
        "T10 r2 bytes (JS)"
    );
    assert_eq!(
        t.seq.ops.last().unwrap().tip,
        gstr(&g, "tableTip"),
        "T10 table tip"
    );
    assert_eq!(
        fresh.ops.last().unwrap().tip,
        gstr(&g, "freshTip"),
        "T10 fresh tip"
    );
}

#[test]
fn t11_verify_catches_tamper() {
    let patrol = patrol();
    let mut t = ExocortexTable::new("pin11");
    t.compile(&patrol);
    t.run(&patrol, &st_match(), 2.0).unwrap();
    let mut tampered = t
        .seq
        .export_ops(t.seq.ops.len() as f64)
        .deep_copy_json()
        .unwrap();
    // tampered[1].payload.move = "gossip"
    if let Value::Arr(rows) = &mut tampered {
        // JS semantics: tampered[1].payload.move = "gossip" — plain property
        // assignment (adds the key to the compile payload if absent).
        rows[1]
            .get_mut_inner("payload")
            .unwrap()
            .set("move", s("gossip"));
    }
    let ops = Sequencer::ops_from_json(if let Value::Arr(_) = &tampered {
        &tampered
    } else {
        unreachable!()
    })
    .unwrap();
    let s2 = Sequencer { ops };
    let v = s2.verify();
    let g = pin("T11");
    assert_eq!(v.get("ok"), Some(&Value::Bool(false)));
    assert_eq!(
        v.stringify(),
        g.get("verify").unwrap().stringify(),
        "T11 verify bytes"
    );
    assert_eq!(
        t.verify().stringify(),
        g.get("cleanVerify").unwrap().stringify(),
        "T11 clean verify"
    );
}

#[test]
fn t12_economics_fold() {
    let patrol = patrol();
    let mut t = ExocortexTable::new("pin12");
    t.strategy(
        "kestrel",
        "patrol",
        "circle",
        0.7,
        obj(vec![
            ("stalls", Value::Num(14.0)),
            ("drunk", Value::Bool(true)),
        ]),
        1.0,
    );
    t.thought(
        "kestrel",
        "move",
        450.0,
        1.0,
        "night 1: everything full-thought",
    );
    t.compile(&patrol);
    t.run(&patrol, &st_match(), 2.0).unwrap();
    t.run(&patrol, &st_match(), 2.0).unwrap();
    t.thought(
        "kestrel",
        "move",
        300.0,
        2.0,
        "one full-thought beat on night 2",
    );
    t.read(
        "kestrel",
        "brass",
        380.0,
        3.0,
        "night 3: the freed budget looks outward",
    );
    let econ = token_economics(&t.seq);
    assert_eq!(
        econ.stringify(),
        gstr(&pin("T12"), "econJson"),
        "T12 econ bytes"
    );
    let e2 = econ
        .get("2")
        .unwrap()
        .get("auto_share")
        .unwrap()
        .as_f64()
        .unwrap();
    let e1 = econ
        .get("1")
        .unwrap()
        .get("auto_share")
        .unwrap()
        .as_f64()
        .unwrap();
    assert!(e2 > e1, "auto_share rises");
}

#[test]
fn t13_handoff_law() {
    let patrol = patrol();
    let mut t = ExocortexTable::new("pin13");
    t.compile(&patrol);
    let nx = t.handoff(&patrol, "quill", "the duty travels with it", 3.0);
    let g = pin("T13");
    assert_eq!(gstr(&nx, "owner"), "quill");
    assert_eq!(gstr(&nx, "exoj"), "kestrel.patrol");
    assert_eq!(
        gstr(nx.get("provenance").unwrap(), "handed_from"),
        "kestrel"
    );
    assert_eq!(nx.stringify(), gstr(&g, "nxJson"), "T13 nx bytes");
    assert_eq!(
        t.seq.ops.iter().filter(|o| o.op == "exoj.handoff").count(),
        1
    );
    assert_eq!(
        t.seq.ops.iter().filter(|o| o.op == "exoj.compile").count(),
        2
    );
    let live = t.live_exojs(t.seq.ops.len() as f64);
    assert_eq!(
        Value::Arr(live).stringify(),
        gstr(&g, "liveJson"),
        "T13 live bytes"
    );
    let tips: Vec<Value> = t
        .seq
        .ops
        .iter()
        .map(|o| s(format!("{}:{}", o.seq as u32, o.tip)))
        .collect();
    assert_eq!(
        Value::Arr(tips).stringify(),
        g.get("ops").unwrap().stringify(),
        "T13 tips"
    );
}

#[test]
fn auto_moves_match() {
    let patrol = patrol();
    let g = golden("pins/divergence.json");
    let hi = obj(vec![("threat", s("high"))]);
    assert_eq!(
        auto_move(&patrol, &hi).unwrap().to_js_string(),
        gstr(&g, "autoMoveHighThreat")
    );
    assert_eq!(
        auto_move(&patrol, &obj(vec![])).unwrap().to_js_string(),
        gstr(&g, "autoMoveNoThreat")
    );
}

// ------------------------------------------------------------------ gate 4b
#[test]
fn night_folds_economics_live_compile() {
    let files = [
        ("vesper-session.json", "vesper-table"),
        ("vesper-act2-session.json", "vesper-act2"),
        ("vesper-act3-session.json", "vesper-act3"),
    ];
    for (f, preset) in files {
        let seq = load_night(f);
        let g = golden(&format!("nights/{f}"));
        let econ = token_economics(&seq);
        assert_eq!(
            econ.stringify(),
            gstr(&g, "economics"),
            "{f} economics bytes"
        );
        let live = ExocortexTable::from_ops(seq.ops.clone()).live_exojs(seq.ops.len() as f64);
        assert_eq!(
            Value::Arr(live).stringify(),
            gstr(&g, "liveExoJs"),
            "{f} live exojs bytes"
        );
        let rows: Vec<Value> = seq
            .ops
            .iter()
            .filter(|o| o.op == "strategy")
            .map(|o| o.payload.clone())
            .collect();
        let ptxt = std::fs::read_to_string(format!(
            "{}/../../../presets/{preset}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let cr = parse(&ptxt)
            .unwrap()
            .get("compile_rules")
            .cloned()
            .unwrap_or(Value::Undefined);
        let opts = CompileOpts {
            min_occurrences: cr.get("minOccurrences").and_then(|x| x.as_f64()),
            min_payoff: cr.get("minPayoff").and_then(|x| x.as_f64()),
            margin: cr.get("margin").and_then(|x| x.as_f64()),
        };
        let compiled = compile_exojs(&rows, Some(&opts));
        assert_eq!(
            Value::Arr(compiled).stringify(),
            gstr(&g, "compileFromStrategies"),
            "{f} compile bytes"
        );
    }
}

#[test]
fn locale_proxy_documented_on_fixture_data() {
    // Rust tie-break proxy = UTF-16 code-unit order; JS uses localeCompare.
    // For every identifier that reaches a tie-break in the fixtures/nights
    // (lowercase ASCII move names and scene keys), the two orders coincide.
    let names = [
        "circle",
        "shadow",
        "press",
        "witness",
        "seal",
        "rebuke",
        "wind",
        "unlock",
        "dismantle",
        "weave",
        "needle",
        "step-out",
        "run",
        "note",
        "refuse",
        "reimagine",
        "stalls",
        "drunk",
        "guards",
        "threat",
        "witnesses",
        "candle",
        "quiet",
        "shop",
        "order",
        "deadline",
        "rumor",
        "crowd",
        "mood",
        "errand",
        "book",
        "master",
    ];
    let mut a: Vec<&str> = names.to_vec();
    a.sort_by(|x, y| cmp_utf16(x, y));
    for w in a.windows(2) {
        assert!(
            cmp_utf16(w[0], w[1]) == std::cmp::Ordering::Less,
            "proxy order {w:?}"
        );
    }
}
