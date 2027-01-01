//! O2 bit-exactness gate (M0/O1 lane style): the restructured `row_tip`
//! preimage path (TLS reused buffer, borrowed-key canon, `js_number_into`)
//! chained over the restructured sha256 copy (kv-tier mechanics, LUT hex)
//! must produce BYTE-IDENTICAL tips to the pre-O2 code. Both old paths are
//! embedded below as the reference: `old_sha` = the fleet-cell copy mechanics
//! (Vec-drain per block + Vec tail + format!-hex), `old_row_tip` = the
//! `sha(&format!("{}|{}|{}|{}|{}", …))` composition. Compared over golden
//! shapes + 2048 mulberry32-fuzzed rows + a 300-row chain.
#![forbid(unsafe_code)]

use erised_seq::canon::top_level_canon;
use erised_seq::jsnum::js_number;
use erised_seq::json::{obj, s, Value};
use erised_seq::rng::{mulberry32, Mulberry32};
use erised_seq::seq::{row_tip, Sequencer, GENESIS};

/// The PRE-O2 sha256 mechanics, verbatim (fleet-cell copy shape).
mod old_sha {
    #[derive(Clone)]
    pub struct Sha256 {
        h: [u32; 8],
        buf: Vec<u8>,
        total: u64,
    }
    impl Sha256 {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        pub fn new() -> Sha256 {
            Sha256 {
                h: [
                    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                    0x1f83d9ab, 0x5be0cd19,
                ],
                buf: Vec::new(),
                total: 0,
            }
        }
        pub fn update(mut self, data: &[u8]) -> Self {
            self.total += data.len() as u64;
            self.buf.extend_from_slice(data);
            let off = 0usize;
            while self.buf.len() - off >= 64 {
                let chunk: Vec<u8> = self.buf.drain(off..off + 64).collect();
                self.compress(&chunk);
            }
            self
        }
        fn compress(&mut self, chunk: &[u8]) {
            let mut w = [0u32; 64];
            for i in 0..16 {
                w[i] = u32::from_be_bytes([
                    chunk[4 * i],
                    chunk[4 * i + 1],
                    chunk[4 * i + 2],
                    chunk[4 * i + 3],
                ]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) = (
                self.h[0], self.h[1], self.h[2], self.h[3], self.h[4], self.h[5], self.h[6],
                self.h[7],
            );
            #[allow(clippy::needless_range_loop)]
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ ((!e) & g);
                let t1 = hh
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(Self::K[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            self.h[0] = self.h[0].wrapping_add(a);
            self.h[1] = self.h[1].wrapping_add(b);
            self.h[2] = self.h[2].wrapping_add(c);
            self.h[3] = self.h[3].wrapping_add(d);
            self.h[4] = self.h[4].wrapping_add(e);
            self.h[5] = self.h[5].wrapping_add(f);
            self.h[6] = self.h[6].wrapping_add(g);
            self.h[7] = self.h[7].wrapping_add(hh);
        }
        pub fn finish(mut self) -> [u8; 32] {
            let bitlen = self.total.wrapping_mul(8);
            let mut tail = Vec::with_capacity(128);
            tail.extend_from_slice(&self.buf);
            tail.push(0x80);
            while tail.len() % 64 != 56 {
                tail.push(0);
            }
            tail.extend_from_slice(&bitlen.to_be_bytes());
            for chunk in tail.chunks_exact(64) {
                self.compress(chunk);
            }
            self.buf.clear();
            let mut out = [0u8; 32];
            for (i, v) in self.h.iter().enumerate() {
                out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
            }
            out
        }
    }
    pub fn sha256_hex(data: &[u8]) -> String {
        let d = Sha256::new().update(data).finish();
        let mut s = String::with_capacity(64);
        for b in d {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }
}

/// The PRE-O2 row_tip composition: seq_num + top_level_canon + sticky_str
/// joined by format!, hashed with the old sha mechanics.
fn old_row_tip(seq: f64, op: &str, payload: &Value, prev: &str, sticky: &Value) -> String {
    let seq_s = js_number(seq).unwrap_or_else(|| "NaN".into());
    let pre = format!(
        "{}|{}|{}|{}|{}",
        seq_s,
        op,
        top_level_canon(payload),
        prev,
        sticky.to_js_string()
    );
    old_sha::sha256_hex(pre.as_bytes())
}

fn fuzz_num(rng: &mut Mulberry32) -> Value {
    let p = rng.next_f64();
    let x = if p < 0.3 {
        (rng.next_f64() * 1e6).floor()
    } else if p < 0.5 {
        rng.next_f64() * 100.0
    } else if p < 0.6 {
        -rng.next_f64() * 1e9
    } else if p < 0.68 {
        0.0
    } else if p < 0.72 {
        -0.0
    } else if p < 0.8 {
        rng.next_f64() * 1e21
    } else if p < 0.86 {
        rng.next_f64() * 1e-7
    } else if p < 0.9 {
        f64::NAN
    } else if p < 0.95 {
        f64::INFINITY
    } else {
        f64::NEG_INFINITY
    };
    Value::Num(x)
}

fn fuzz_str(rng: &mut Mulberry32) -> String {
    let pool = [
        "fountain",
        "he said \"hi\"",
        "back\\slash",
        "tab\there",
        "nl\nhere",
        "\u{1}ctl\u{1f}",
        "é ünicode",
        "日本語",
        "\u{1f600}smile",
        "",
        "0",
        "true",
    ];
    pool[(rng.next_f64() * pool.len() as f64) as usize].to_string()
}

fn fuzz_value(rng: &mut Mulberry32, depth: u32) -> Value {
    let pick = rng.next_f64();
    if depth == 0 || pick < 0.2 {
        let p2 = rng.next_f64();
        if p2 < 0.3 {
            fuzz_num(rng)
        } else if p2 < 0.55 {
            Value::Str(fuzz_str(rng))
        } else if p2 < 0.7 {
            Value::Bool(rng.next_f64() < 0.5)
        } else if p2 < 0.8 {
            Value::Null
        } else if p2 < 0.9 {
            Value::Undefined
        } else {
            fuzz_num(rng)
        }
    } else if pick < 0.5 {
        let n = (rng.next_f64() * 4.0) as usize;
        Value::Arr((0..n).map(|_| fuzz_value(rng, depth - 1)).collect())
    } else {
        let n = (rng.next_f64() * 5.0) as usize;
        let keys = [
            "who", "text", "n", "to", "dial", "scene", "stalls", "zzz", "a", "",
        ];
        let mut pairs: Vec<(String, Value)> = Vec::new();
        for _ in 0..n {
            let k = keys[(rng.next_f64() * keys.len() as f64) as usize];
            pairs.push((k.to_string(), fuzz_value(rng, depth - 1)));
        }
        // duplicate-key stress (canon_key_list keeps both; push_with_list
        // emits the first match twice — old and new must agree on that)
        if rng.next_f64() < 0.15 && !pairs.is_empty() {
            let k = pairs[0].0.clone();
            pairs.push((k, fuzz_value(rng, depth - 1)));
        }
        Value::Obj(pairs)
    }
}

#[test]
fn o2_row_tip_matches_old_composition() {
    let mut rng = mulberry32(0x02B0B2);
    let ops = [
        "strategy",
        "say",
        "set",
        "roll",
        "",
        "scene.enter",
        "rewind",
    ];
    let stickies = [
        Value::Bool(true),
        Value::Bool(false),
        Value::Str("x".into()),
        Value::Num(1.0),
        Value::Null,
        Value::Undefined,
        Value::Arr(vec![Value::Num(1.0), Value::Null]),
    ];
    let tip64 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    // golden shapes first: the real B2 bench row + a night-typical strategy
    let bench_style = obj(vec![
        ("why", s("bench")),
        ("n", Value::Num(3.0)),
        (
            "scene",
            obj(vec![
                ("stalls", Value::Num(14.0)),
                ("drunk", Value::Bool(true)),
            ]),
        ),
    ]);
    assert_eq!(
        row_tip(
            1.0,
            "init",
            &obj(vec![("name", s("bench"))]),
            GENESIS,
            &Value::Bool(false)
        ),
        old_row_tip(
            1.0,
            "init",
            &obj(vec![("name", s("bench"))]),
            GENESIS,
            &Value::Bool(false)
        )
    );
    assert_eq!(
        row_tip(2.0, "strategy", &bench_style, tip64, &Value::Bool(false)),
        old_row_tip(2.0, "strategy", &bench_style, tip64, &Value::Bool(false))
    );
    for i in 0..2048usize {
        let payload = fuzz_value(&mut rng, 3);
        let op = ops[(rng.next_f64() * ops.len() as f64) as usize];
        let sticky = stickies[i % stickies.len()].clone();
        let seq = if i % 97 == 0 {
            2.5
        } else if i % 101 == 0 {
            1e21
        } else if i % 103 == 0 {
            f64::NAN
        } else if i % 107 == 0 {
            f64::INFINITY
        } else if i % 109 == 0 {
            -0.0
        } else {
            (i as f64) + 1.0
        };
        let prev = if i % 3 == 0 { GENESIS } else { tip64 };
        assert_eq!(
            row_tip(seq, op, &payload, prev, &sticky),
            old_row_tip(seq, op, &payload, prev, &sticky),
            "fuzz case {i} seq {seq} op {op}"
        );
    }
}

#[test]
fn o2_append_chain_byte_identical_to_old_chain() {
    let mut rng = mulberry32(0x02C0C3);
    let mut seqr = Sequencer::new();
    let mut prev = GENESIS.to_string();
    for i in 0..300usize {
        let payload = fuzz_value(&mut rng, 2);
        let sticky = i % 4 == 0;
        let want_prev = prev.clone();
        let want_tip = old_row_tip(
            (i as f64) + 1.0,
            "strategy",
            &payload,
            &want_prev,
            &Value::Bool(sticky),
        );
        let row = seqr.append("strategy", payload, sticky);
        assert_eq!(row.prev, want_prev, "chain prev at {i}");
        assert_eq!(row.tip, want_tip, "chain tip at {i}");
        // the stored ledger row carries the same bytes
        let stored = &seqr.ops[i];
        assert_eq!(stored.tip, want_tip);
        assert_eq!(stored.prev, want_prev);
        prev = row.tip.clone();
    }
    // verify() (row_tip over stored rows) agrees with the stored chain
    let v = seqr.verify();
    assert!(matches!(v.get("ok"), Some(Value::Bool(true))));
    assert_eq!(v.get("tip").and_then(|t| t.as_str()), Some(prev.as_str()));
}
