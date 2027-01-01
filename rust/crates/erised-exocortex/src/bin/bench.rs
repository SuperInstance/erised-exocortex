#![forbid(unsafe_code)]
//! Pre-registered Lane C benches (rust/tools/bench_prereg.md). Same workloads
//! and round counts as rust/tools/bench_js.mjs; JS was measured first.
//!
//!   cargo run --release --bin bench -- <repo-root>

use erised_exocortex::{
    deadband_verdict, deadband_verdict_scalars, token_economics, CompileOpts, DeadbandView,
};
use erised_seq::json::{obj, parse, s, Value};
use erised_seq::seq::Sequencer;
use std::path::Path;
use std::time::Instant;

fn nights(root: &Path) -> Vec<String> {
    [
        "nights/vesper-session.json",
        "nights/vesper-act2-session.json",
        "nights/vesper-act3-session.json",
    ]
    .iter()
    .map(|f| std::fs::read_to_string(root.join(f)).expect("night file readable"))
    .collect()
}

fn replay_once(texts: &[String]) {
    for txt in texts {
        let v = parse(txt).expect("night parses");
        let ops = Sequencer::ops_from_json(v.get("ops").unwrap()).unwrap();
        let seq = Sequencer { ops };
        let _ = seq.verify();
        let k = seq.ops.len() as f64;
        let _ = seq.state_at(k);
        let _ = token_economics(&seq);
    }
}

fn replay_parallel(texts: &[String]) {
    std::thread::scope(|sc| {
        let hs: Vec<_> = texts
            .iter()
            .map(|t| {
                sc.spawn(move || {
                    let v = parse(t).expect("night parses");
                    let ops = Sequencer::ops_from_json(v.get("ops").unwrap()).unwrap();
                    let seq = Sequencer { ops };
                    let ok = matches!(seq.verify().get("ok"), Some(Value::Bool(true)));
                    (ok, seq.ops.len())
                })
            })
            .collect();
        for h in hs {
            let (ok, _) = h.join().expect("lane");
            assert!(ok);
        }
    });
}

fn report(name: &str, iters: usize, mut f: impl FnMut(usize)) {
    let mut times = Vec::new();
    for i in 0..iters {
        let t0 = Instant::now();
        f(i);
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(|a, b| a.total_cmp(b));
    println!(
        "{{\"bench\":\"{name}\",\"runtime\":\"rust release\",\"iters\":{iters},\"medianMs\":{:.3},\"minMs\":{:.3},\"maxMs\":{:.3}}}",
        times[times.len() / 2],
        times[0],
        times[times.len() - 1]
    );
}

fn patrol() -> Value {
    obj(vec![
        ("exoj", s("kestrel.patrol")),
        ("version", Value::Num(1.0)),
        ("owner", s("kestrel")),
        ("triggerShape", s("patrol")),
        (
            "policy",
            Value::Arr(vec![
                obj(vec![
                    ("when", obj(vec![("threat", s("high"))])),
                    ("move", s("shadow")),
                ]),
                obj(vec![("when", obj(vec![])), ("move", s("circle"))]),
            ]),
        ),
        (
            "deadband",
            obj(vec![
                (
                    "expected",
                    obj(vec![
                        ("stalls", Value::Num(14.0)),
                        ("drunk", Value::Bool(true)),
                        ("guards", s("fountain")),
                    ]),
                ),
                (
                    "weights",
                    obj(vec![
                        ("stalls", Value::Num(0.5)),
                        ("drunk", Value::Num(0.3)),
                        ("guards", Value::Num(0.2)),
                    ]),
                ),
                ("max", Value::Num(0.31)),
            ]),
        ),
        (
            "provenance",
            obj(vec![
                ("nights", Value::Arr(vec![Value::Num(1.0), Value::Num(2.0)])),
                ("occurrences", Value::Num(4.0)),
                ("payoff", Value::Num(0.7)),
                ("variance", Value::Num(0.11)),
            ]),
        ),
    ])
}

fn t7_rows() -> Vec<Value> {
    [
        (
            "kestrel",
            "patrol",
            "circle",
            0.6,
            1.0,
            vec![("stalls", 14.0), ("drunk", 1.0), ("guards", 0.0)],
        ),
        (
            "kestrel",
            "patrol",
            "circle",
            0.7,
            1.0,
            vec![("stalls", 14.0), ("drunk", 1.0), ("guards", 0.0)],
        ),
        (
            "kestrel",
            "patrol",
            "circle",
            0.8,
            2.0,
            vec![("stalls", 13.0), ("drunk", 1.0), ("guards", 0.0)],
        ),
    ]
    .into_iter()
    .map(|(who, shape, mv, payoff, night, _)| {
        obj(vec![
            ("who", s(who)),
            ("shape", s(shape)),
            ("move", s(mv)),
            ("payoff", Value::Num(payoff)),
            ("night", Value::Num(night)),
            (
                "scene",
                obj(vec![
                    (
                        "stalls",
                        Value::Num(if who == "kestrel" && payoff == 0.8 {
                            13.0
                        } else {
                            14.0
                        }),
                    ),
                    ("drunk", Value::Bool(true)),
                    ("guards", s("fountain")),
                ]),
            ),
        ])
    })
    .chain([
        obj(vec![
            ("who", s("brass")),
            ("shape", s("tinker")),
            ("move", s("wind")),
            ("payoff", Value::Num(0.5)),
            ("night", Value::Num(1.0)),
            ("scene", obj(vec![("shop", Value::Bool(true))])),
        ]),
        obj(vec![
            ("who", s("brass")),
            ("shape", s("tinker")),
            ("move", s("wind")),
            ("payoff", Value::Num(0.2)),
            ("night", Value::Num(2.0)),
            ("scene", obj(vec![("shop", Value::Bool(true))])),
        ]),
    ])
    .collect()
}

fn main() {
    let root = std::env::args()
        .nth(1)
        .map(|p| Path::new(p.as_str()).to_path_buf())
        .unwrap_or_else(|| Path::new("..").to_path_buf());
    let texts = nights(&root);

    report("night_replay", 10, |_| replay_once(&texts));
    report("night_replay_parallel3", 10, |_| replay_parallel(&texts));

    let sample = parse(&texts[0]).unwrap();
    let sample_ops = sample.get("ops").unwrap().items().to_vec();
    let payload = sample_ops
        .iter()
        .find(|o| o.get("op").and_then(|x| x.as_str()) == Some("strategy"))
        .unwrap()
        .get("payload")
        .unwrap()
        .clone();
    report("append_throughput", 3, |_| {
        let mut seq = Sequencer::new();
        seq.append("init", obj(vec![("name", s("bench"))]), false);
        for _ in 0..100_000 {
            seq.append("strategy", payload.clone(), false);
        }
    });

    let pat = patrol();
    let states = [
        obj(vec![
            ("stalls", Value::Num(14.0)),
            ("drunk", Value::Bool(true)),
            ("guards", s("fountain")),
        ]),
        obj(vec![
            ("stalls", Value::Num(7.0)),
            ("drunk", Value::Bool(true)),
            ("guards", s("fountain")),
        ]),
        obj(vec![
            ("stalls", Value::Num(6.0)),
            ("drunk", Value::Bool(false)),
            ("guards", s("gone")),
        ]),
        obj(vec![
            ("stalls", Value::Num(20.0)),
            ("drunk", Value::Bool(true)),
            ("guards", s("counter")),
            ("threat", s("high")),
        ]),
    ];
    report("divergence_scan", 5, |_| {
        let mut acc = 0.0f64;
        for i in 0..1_000_000usize {
            acc += deadband_verdict(&pat, &states[i & 3])
                .get("divergence")
                .unwrap()
                .as_f64()
                .unwrap();
        }
        assert!(acc > 0.0);
    });
    report("divergence_scan_scalars", 5, |_| {
        let mut acc = 0.0f64;
        for i in 0..1_000_000usize {
            acc += deadband_verdict_scalars(&pat, &states[i & 3]).0;
        }
        assert!(acc > 0.0);
    });
    let patview = DeadbandView::compile(&pat);
    report("divergence_scan_typed", 5, |_| {
        let mut acc = 0.0f64;
        for i in 0..1_000_000usize {
            acc += patview.verdict(&states[i & 3]).0;
        }
        assert!(acc > 0.0);
    });

    let rows = t7_rows();
    report("compile_exojs", 3, |_| {
        for _ in 0..100_000 {
            let out = compile_out(&rows);
            assert_eq!(out.len(), 1);
        }
    });
}

fn compile_out(rows: &[Value]) -> Vec<Value> {
    erised_exocortex::compile_exojs(rows, Some(&CompileOpts::default()))
}
