#![forbid(unsafe_code)]
//! M0 SHA-ceiling harness (QB7b §1.7, prereg: rust/tools/sha_ceil_prereg.md).
//! One leg per process so every burst is short and tenancy-stamped by the
//! runner. Never a workspace member; publish=false.
//!
//!   sha-ceil kat                        -> KAT + cross-copy check (exit 1 on fail)
//!   sha-ceil leg <erised|kv> <bytes> <raw|hex>
//!   sha-ceil hexonly                    -> S4: format! vs LUT on fixed digest
//!   sha-ceil append <repo-root>         -> S6: erised B2 workload, 1 warmup + 5 samples

use std::time::Instant;

#[allow(dead_code)]
mod kvtier;

fn iters_for(bytes: usize) -> usize {
    match bytes {
        0..=576 => 1_000_000,
        577..=1024 => 500_000,
        1025..=4096 => 200_000,
        _ => 5_000,
    }
}

fn samples_for(bytes: usize) -> usize {
    if bytes <= 1024 {
        11 // warmup runs are additional (3)
    } else {
        8
    }
}

fn kat_fail() -> bool {
    let v: Vec<(Vec<u8>, &str)> = vec![
        (Vec::new(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        (
            b"abc".to_vec(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            vec![0x61u8; 1_000_000],
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
        ),
    ];
    let mut bad = false;
    for (data, want) in &v {
        let a = erised_seq::sha256::sha256_hex(data);
        let b = kvtier::sha256_hex(data);
        if &a != want {
            eprintln!("erised KAT fail len={} got={a} want={want}", data.len());
            bad = true;
        }
        if &b != want {
            eprintln!("kv KAT fail len={} got={b} want={want}", data.len());
            bad = true;
        }
    }
    for n in [64usize, 163, 256, 320, 576, 1024, 4096, 65536] {
        let d = vec![0x78u8; n];
        if erised_seq::sha256::sha256(&d) != kvtier::sha256(&d) {
            eprintln!("cross-copy mismatch at len {n}");
            bad = true;
        }
    }
    bad
}

fn run_leg(imp: &str, bytes: usize, mode: &str) {
    let data = vec![0x78u8; bytes];
    let iters = iters_for(bytes);
    let nsamples = samples_for(bytes);
    let run = |i: usize| -> f64 {
        let t0 = Instant::now();
        let mut acc: u64 = 0;
        if imp == "erised" {
            if mode == "raw" {
                for _ in 0..iters {
                    let d = erised_seq::sha256::sha256(&data);
                    acc ^= d[0] as u64 ^ (d[31] as u64) << 8 ^ i as u64;
                }
            } else {
                for _ in 0..iters {
                    let h = erised_seq::sha256::sha256_hex(&data);
                    acc ^= h.as_bytes()[0] as u64 ^ (h.as_bytes()[63] as u64) << 8 ^ i as u64;
                }
            }
        } else if mode == "raw" {
            for _ in 0..iters {
                let d = kvtier::sha256(&data);
                acc ^= d[0] as u64 ^ (d[31] as u64) << 8 ^ i as u64;
            }
        } else {
            for _ in 0..iters {
                let h = kvtier::sha256_hex(&data);
                acc ^= h.as_bytes()[0] as u64 ^ (h.as_bytes()[63] as u64) << 8 ^ i as u64;
            }
        }
        std::hint::black_box(acc);
        t0.elapsed().as_secs_f64() * 1e9 / iters as f64
    };
    for _ in 0..3 {
        run(0);
    }
    let mut t: Vec<f64> = (0..nsamples).map(|i| run(i)).collect();
    t.sort_by(|a, b| a.total_cmp(b));
    println!(
        "{{\"bench\":\"sha_ceil\",\"impl\":\"{imp}\",\"bytes\":{bytes},\"mode\":\"{mode}\",\"iters\":{iters},\"samples\":{nsamples},\"medianNs\":{:.1},\"minNs\":{:.1},\"maxNs\":{:.1}}}",
        t[nsamples / 2],
        t[0],
        t[nsamples - 1]
    );
}

fn hexonly() {
    let d = erised_seq::sha256::sha256(b"m0-hex-seed");
    // format! path (family-cell mechanics)
    let mut times = Vec::new();
    for _ in 0..3 {
        let t0 = Instant::now();
        for _ in 0..1_000_000 {
            let mut s = String::with_capacity(64);
            for b in &d {
                s.push_str(&format!("{b:02x}"));
            }
            std::hint::black_box(s);
        }
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let mut rt = Vec::new();
    for _ in 0..3 {
        let t0 = Instant::now();
        for _ in 0..1_000_000 {
            std::hint::black_box(kvtier::hex(&d));
        }
        rt.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(|a, b| a.total_cmp(b));
    rt.sort_by(|a, b| a.total_cmp(b));
    println!(
        "{{\"bench\":\"hex_only\",\"formatMs\":{:.3},\"lutMs\":{:.3},\"iters\":1000000}}",
        times[1],
        rt[1]
    );
}

fn append(root: &str) {
    use erised_seq::json::parse;
    use erised_seq::seq::Sequencer;
    let txt = std::fs::read_to_string(format!("{root}/nights/vesper-session.json")).expect("night");
    let v = parse(&txt).expect("parse");
    let ops = v.get("ops").unwrap().items().to_vec();
    let payload = ops
        .iter()
        .find(|o| o.get("op").and_then(|x| x.as_str()) == Some("strategy"))
        .unwrap()
        .get("payload")
        .unwrap()
        .clone();
    fn one_run(payload: &erised_seq::json::Value) -> f64 {
        let t0 = Instant::now();
        let mut seq = Sequencer::new();
        seq.append(
            "init",
            erised_seq::json::obj(vec![("name", erised_seq::json::s("bench"))]),
            false,
        );
        for _ in 0..100_000 {
            seq.append("strategy", payload.clone(), false);
        }
        let el = t0.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box(seq.ops.len());
        el
    }
    one_run(&payload); // warmup
    let mut ms: Vec<f64> = (0..5).map(|_| one_run(&payload)).collect();
    ms.sort_by(|a, b| a.total_cmp(b));
    println!(
        "{{\"bench\":\"append_rust\",\"rows\":100000,\"medianMs\":{:.1},\"samples\":[{}]}}",
        ms[2],
        ms.iter()
            .map(|x| format!("{x:.1}"))
            .collect::<Vec<_>>()
            .join(",")
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("kat");
    if cmd == "kat" {
        if kat_fail() {
            eprintln!("KAT/CROSS-COPY MISMATCH — refusing");
            std::process::exit(1);
        }
        println!("{{\"kat\":\"pass\"}}");
        return;
    }
    if kat_fail() {
        eprintln!("KAT/CROSS-COPY MISMATCH — refusing");
        std::process::exit(1);
    }
    match cmd {
        "leg" => {
            let imp = args.get(2).map(|s| s.as_str()).expect("impl");
            let bytes: usize = args.get(3).expect("bytes").parse().expect("num");
            let mode = args.get(4).map(|s| s.as_str()).expect("mode");
            run_leg(imp, bytes, mode);
        }
        "hexonly" => hexonly(),
        "append" => append(args.get(2).expect("repo-root")),
        _ => {
            eprintln!("usage: sha-ceil kat|leg <erised|kv> <bytes> <raw|hex>|hexonly|append <root>");
            std::process::exit(2);
        }
    }
}
