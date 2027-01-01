#![forbid(unsafe_code)]
//! CLI: verify / scrub / economics over committed nights (QB6 §5.3).
//!
//!   erised-exocortex verify <session.json>
//!   erised-exocortex verify-nights <a.json> <b.json> [c.json...]   # parallel
//!   erised-exocortex scrub <session.json> [k]
//!   erised-exocortex economics <session.json>
//!   erised-exocortex mint <session.json> <passphrase>
//!
//! Replay is OPS ONLY: call_log/referee_log are not chain material (QB6 §6.1).

use erised_exocortex::token_economics;
use erised_seq::json::Value;
use erised_seq::seq::Sequencer;
use std::process::exit;

fn load_ops(path: &str) -> Result<Sequencer, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let v = erised_seq::json::parse(&text).map_err(|e| format!("{path}: {e}"))?;
    let ops = v
        .get("ops")
        .ok_or_else(|| format!("{path}: no ops array"))?;
    let ops = Sequencer::ops_from_json(ops)?;
    Ok(Sequencer { ops })
}

fn cmd_verify(path: &str) -> i32 {
    match load_ops(path) {
        Ok(seq) => {
            let v = seq.verify();
            println!("{}", v.stringify());
            if matches!(v.get("ok"), Some(Value::Bool(true))) {
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("ERROR {e}");
            2
        }
    }
}

/// Independent chains => legal parallel lanes (QB6 §4.3).
fn cmd_verify_nights(paths: &[String]) -> i32 {
    let mut slots: Vec<Option<Value>> = (0..paths.len()).map(|_| None).collect();
    std::thread::scope(|sc| {
        let mut handles = Vec::new();
        for (i, p) in paths.iter().enumerate() {
            handles.push(sc.spawn(move || {
                let v = match load_ops(p) {
                    Ok(seq) => seq.verify(),
                    Err(e) => erised_seq::json::obj(vec![
                        ("ok", Value::Bool(false)),
                        ("error", erised_seq::json::s(e)),
                    ]),
                };
                (i, v)
            }));
        }
        for h in handles {
            let (i, v) = h.join().expect("verify lane panicked");
            slots[i] = Some(v);
        }
    });
    let mut all_ok = true;
    for (p, v) in paths.iter().zip(slots.iter()) {
        let v = v.as_ref().expect("lane filled");
        println!("{p}\t{}", v.stringify());
        if !matches!(v.get("ok"), Some(Value::Bool(true))) {
            all_ok = false;
        }
    }
    if all_ok {
        0
    } else {
        1
    }
}

/// JS String#slice(0, 3000) counts UTF-16 code units; match it.
fn js_slice3000(s: &str) -> String {
    let mut units = 0usize;
    let mut out = String::new();
    for c in s.chars() {
        let w = if (c as u32) > 0xFFFF { 2 } else { 1 };
        if units + w > 3000 {
            break;
        }
        units += w;
        out.push(c);
    }
    out
}

fn cmd_scrub(path: &str, k: Option<&str>) -> i32 {
    let seq = match load_ops(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ERROR {e}");
            return 2;
        }
    };
    let kk: f64 = match k {
        Some(t) => t.parse().unwrap_or(seq.ops.len() as f64),
        None => seq.ops.len() as f64,
    };
    let kk = if t_is_nan_like(k) {
        seq.ops.len() as f64
    } else {
        kk
    };
    let st = seq.state_at(kk);
    println!("{}", js_slice3000(&st.stringify_pretty2()));
    0
}

fn t_is_nan_like(k: Option<&str>) -> bool {
    matches!(k, Some(t) if t.parse::<f64>().is_err())
}

fn cmd_economics(path: &str) -> i32 {
    let seq = match load_ops(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ERROR {e}");
            return 2;
        }
    };
    println!("{}", token_economics(&seq).stringify_pretty2());
    0
}

fn cmd_mint(path: &str, passphrase: &str) -> i32 {
    let seq = match load_ops(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ERROR {e}");
            return 2;
        }
    };
    println!("{}", seq.mint(passphrase).stringify());
    0
}

fn usage() -> ! {
    eprintln!("usage:\n  verify <session.json>\n  verify-nights <a.json> [b.json c.json]\n  scrub <session.json> [seq]\n  economics <session.json>\n  mint <session.json> <passphrase>");
    exit(1)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.as_slice() {
        [cmd, path] if cmd == "verify" => cmd_verify(path),
        [cmd, rest @ ..] if cmd == "verify-nights" && !rest.is_empty() => cmd_verify_nights(rest),
        [cmd, path] if cmd == "scrub" => cmd_scrub(path, None),
        [cmd, path, k] if cmd == "scrub" => cmd_scrub(path, Some(k)),
        [cmd, path] if cmd == "economics" => cmd_economics(path),
        [cmd, path, pass] if cmd == "mint" => cmd_mint(path, pass),
        _ => usage(),
    };
    exit(code);
}
