//! mulberry32 — the platonic dice stream of engine.mjs.
//!
//! Vendored per QB6 §2.1 (zero-dep family crates); same stream as the exoj
//! receipts mulberry32 (Lane A's exoj-core keeps a byte-identical copy with
//! the same KAT vectors). All JS bitwise math is mod-2^32 bit patterns, so
//! the u32 wrapping ops here are exact; `Math.imul` -> `wrapping_mul`.

#[derive(Clone, Debug)]
pub struct Mulberry32 {
    a: u32,
}

impl Mulberry32 {
    /// `mulberry32(seed)` — JS `a |= 0` is a bit-preserving i32 view.
    pub fn new(seed: u32) -> Self {
        Self { a: seed }
    }
    /// One draw: `((t ^ (t >>> 14)) >>> 0) / 4294967296`.
    pub fn next_f64(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6d2b79f5);
        let a = self.a;
        let mut t = (a ^ (a >> 15)).wrapping_mul(a | 1);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t))) ^ t;
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
}

pub fn mulberry32(seed: u32) -> Mulberry32 {
    Mulberry32::new(seed)
}
