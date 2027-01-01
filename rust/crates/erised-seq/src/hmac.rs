//! HMAC-SHA256 (RFC 2104) built on the vendored sha256 — checkpoint mint.

use crate::sha256::{sha256, Sha256};

const BLOCK: usize = 64;

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k: Vec<u8> = if key.len() > BLOCK {
        sha256(key).to_vec()
    } else {
        key.to_vec()
    };
    k.resize(BLOCK, 0);
    let ipad: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    let inner = Sha256::new().update(&ipad).update(msg).finish();
    Sha256::new().update(&opad).update(&inner).finish()
}

pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    // O2: shared lookup-table hex (same bytes as the old format! loop; M0
    // receipt — format!-hex cost 923 ns per hash).
    crate::sha256::hex(&hmac_sha256(key, msg))
}
