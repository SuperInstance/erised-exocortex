#![forbid(unsafe_code)]
//! # erised-seq
//!
//! Rust rebuild of the vendored erised-sequencer ledger from
//! SuperInstance/erised-exocortex `engine.mjs` (pin b53e9e87). QB6 §5.3 Lane C.
//!
//! * Zero dependencies, `#![forbid(unsafe_code)]`, MSRV 1.75.
//! * JS is the oracle: bit-exactness is identity (see `tests/differential.rs`).
//! * Vendored FIPS 180-4 sha256 (provenance in `sha256.rs`), HMAC-SHA256
//!   (`hmac.rs`), mulberry32 (`rng.rs`), an exact ECMAScript JSON model
//!   (`json.rs`, `jsnum.rs`), and the erised top-level canon dialect
//!   (`canon.rs` — recursive PropertyList, NOT a recursive key sort).
//!
//! The ledger: `append` with `sha256(seq|op|canon(payload)|prev|sticky)`,
//! genesis `"genesis"`, platonic dice re-derived from tips, rewind + sticky
//! scars with an interval unwind index, `verify`, and HMAC checkpoints.

pub mod canon;
pub mod hmac;
pub mod jsnum;
pub mod json;
pub mod rng;
pub mod seq;
pub mod sha256;

pub use canon::{cmp_utf16, top_level_canon};
pub use hmac::{hmac_sha256, hmac_sha256_hex};
pub use jsnum::{js_number, js_round, js_to_fixed};
pub use json::Value;
pub use rng::{mulberry32, Mulberry32};
pub use seq::{platonic_roll, sha, solid_sides, Op, Roll, SeqError, Sequencer, GENESIS};
pub use sha256::{sha256, sha256_hex, Sha256};
