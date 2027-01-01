// Provenance (QB7b §3.3 law): vendored 2026-12-31 from ~/kv-tier/src/sha256.rs
// source file sha256 4143292dfb15b468591c65e5966537800b4814712e4235027aac635d6947800a
// license MIT OR Apache-2.0 (kv-tier Cargo.toml). Compression function frozen.
// Only edits: this header; tests module dropped (KATs run in main.rs cross-check).
//! Minimal SHA-256 (FIPS 180-4), zero dependencies.
//!
//! Mirrors the in-house structure carried by `write-witness` / `eval-seal`
//! (gguf-mmap lineage), with one deliberate deviation: `update` takes
//! `&mut self` and compresses straight out of the caller's slice, because
//! this crate hashes multi-GiB blobs streamed block-by-block and the
//! builder-style `update(self)` variant re-allocated a `Vec` per 64-byte
//! chunk. API shape and digests are otherwise the house standard; KATs
//! against the published vectors live in `tests/sha256_kat.rs`.

/// Incremental SHA-256 hasher: `update` chunks, then `finish`.
pub struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buflen: usize,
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

    /// Fresh hasher.
    pub fn new() -> Sha256 {
        Sha256 {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buflen: 0,
            total: 0,
        }
    }

    /// Feed more data. Allocates nothing; compresses full 64-byte windows
    /// directly out of `data`.
    pub fn update(&mut self, data: &[u8]) {
        self.total += data.len() as u64;
        let mut off = 0usize;
        if self.buflen > 0 {
            let want = 64 - self.buflen;
            let take = want.min(data.len());
            self.buf[self.buflen..self.buflen + take].copy_from_slice(&data[..take]);
            self.buflen += take;
            off = take;
            if self.buflen == 64 {
                let chunk = self.buf;
                self.compress(&chunk);
                self.buflen = 0;
            }
        }
        while data.len() - off >= 64 {
            self.compress(&data[off..off + 64]);
            off += 64;
        }
        if off < data.len() {
            self.buf[..data.len() - off].copy_from_slice(&data[off..]);
            self.buflen = data.len() - off;
        }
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
            self.h[0], self.h[1], self.h[2], self.h[3], self.h[4], self.h[5], self.h[6], self.h[7],
        );
        for (&wi, &ki) in w.iter().zip(Self::K.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(ki)
                .wrapping_add(wi);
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

    /// Finalize: pad (0x80, zeros, 64-bit big-endian bit length), compress
    /// the tail, return the digest.
    pub fn finish(&mut self) -> [u8; 32] {
        let bitlen = self.total.wrapping_mul(8);
        self.buf[self.buflen] = 0x80;
        if self.buflen >= 56 {
            // The marker lands in the overflow block: finish this block,
            // then pad a fresh zeroed one.
            for b in &mut self.buf[self.buflen + 1..] {
                *b = 0;
            }
            let chunk = self.buf;
            self.compress(&chunk);
            self.buf = [0u8; 64];
        } else {
            // Zero AFTER the marker — wiping buf[buflen] here silently
            // corrupts every digest (caught by the external KATs, not by
            // internal incremental-vs-oneshot consistency).
            for b in &mut self.buf[self.buflen + 1..56] {
                *b = 0;
            }
        }
        self.buf[56..64].copy_from_slice(&bitlen.to_be_bytes());
        let chunk = self.buf;
        self.compress(&chunk);
        let mut out = [0u8; 32];
        for (i, v) in self.h.iter().enumerate() {
            out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
        }
        out
    }

    /// Finalize to lowercase hex.
    pub fn finish_hex(&mut self) -> String {
        hex(&self.finish())
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

/// Lowercase hex of a 32-byte digest.
pub fn hex(d: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(64);
    for b in d {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

/// SHA-256 digest of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finish()
}

/// Lowercase hex SHA-256 of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    hex(&sha256(data))
}
