# M0 — SHA CEILING PRE-REGISTRATION (QB7b §1.7, measurement lane)

Pre-registered 2026-12-31 (this lane, branch `opt/o1-divergence`) BEFORE any Rust
timing was taken. Protocol: QB7b `fleet-handoff/grok-lanes/qb7b-family-perf-closeout/report.md`
§1.7. QB7b left open parameters; pinned here, then measured. Box: Thor (aarch64,
14 cores, CPU part 0xd83 = Neoverse-V3AE per QB7b §1.1, max 2.601 GHz, schedutil
governor — governor/cores NOT pinned: no root; taskset mask instead).

## Pinned parameters (QB7b open items)

1. **Size classes.** QB7b S0–S3 (64B, 256B, 576B, 4096B) + lane-brief band
   (chain rows, 1KiB, 64KiB). Chain row: brief said 200–400B; the REAL erised B2
   preimage measured 160–163B (`seq|op|canon(payload)|prev|sticky`, night-1
   strategy payload, first 2000 rows) [real]. Classes: **64, 163 (real chain row),
   256 (KAT/exoj-diag twin), 320 (band midpoint), 576, 1024, 4096, 65536 B**, all
   `0x78`-filled per QB7b.
2. **Iters/sample:** 1e6 for ≤576B; 5e5 for 1KiB; 2e5 for 4KiB; 5e3 for 64KiB.
3. **Samples:** warmup 3, measure **11** for ≤1KiB classes, **8** for ≥4KiB classes
   (QB7b "warmup 3, measure 11, median" + lane-brief ≥5 + the ≤90s burst law;
   every leg ≤90s wall). Report median + min/max spread.
4. **Rust sides:** (a) **family-cell copy** = `erised-seq/src/sha256.rs` @ this
   branch (Vec-drain + `format!` hex — mechanically the fleet-cell copy), (b)
   **best current scalar copy** = kv-tier `src/sha256.rs` vendored into the
   harness with provenance header (`&mut self`, [u8;64] buffer, LUT hex,
   allocation-free finish). Each: raw digest + hex modes.
5. **Node side:** node v22.23.4 (oracle node per Lane C), `node:crypto`
   createHash sha256, `digest('hex')` (production shape) + `digest()` raw
   (reference).
6. **Tenancy:** `/proc/loadavg` + `pgrep -af thor_math` immediately before and
   after EVERY leg. **CONTENDED** if 1-min load > 6 (QB7b §1.7 — stricter than the
   brief's 8; the design-of-record governs) OR thor_math_queue.py resident. thor_math
   is resident tonight → expect CONTENDED labels; measure anyway, label honestly,
   no speedup claim from contended blocks (receipts still land).
7. **Order:** all JS legs first, then Rust legs. Both sides `taskset -c 4-11`
   (Lane C mask). Record cpufreq governor/min/max/cur (not pinnable without root).
8. **S4 hex-only:** fixed `[u8;32]`: Rust `format!`-hex vs LUT-hex loops.
9. **S5 garden_append:** SKIPPED by scope guard (this lane is M0 receipt + O1
   erised only; garden re-receipt belongs to O2/O3). Documented deviation.
10. **S6 erised_append re-receipt:** existing B2 workload (fresh Sequencer, init +
    1e5 strategy appends), 5 samples, JS first, same night as O1 benches (also
    doubles as O1's same-night baseline block).
11. **S7 sha_share:** by subtraction per QB7b option — erised append = 1 sha256
    per row → SHA-rust share = S163(erised,hex) × 1e5 ÷ Rust_append_ms;
    implied safe-only floor ratio = JS_ms ÷ (Rust_ms − (SHA_erised − (SHA_node)) × rows).

## KAT guard (every Rust leg, pre-timing)

Both impls digest: `""` → e3b0c442…b855, `"abc"` → ba7816bf…15ad,
1e6×`a` → cdc76e5c…2cd0 (FIPS vector; an earlier draft of this file said
1000×`a` — corrected BEFORE any timing: 1000×`a` is 41edece4…, cross-copy
equality already confirms both impls agree on it); harness refuses to time
if any mismatch.
kv-tier vendored copy: source sha256 4143292dfb15b468591c65e5966537800b4814712e4235027aac635d6947800a,
header records it; digests must equal erised-seq's on every size class (cross-copy
equality check, Rank-9 style KAT).

## Pass/fail (verbatim QB7b §1.7)

- Ceiling established when S1(256B) Rust-hex on best scalar copy stays within 15%
  of 1983 ns AND Node within 15% of 852 ns, same night.
- "0.54× is SHA-ISA-only" FALSIFIED if replacing hex+buffer alone moves erised
  append ≥15% (measured in O2 lane; M0 receipts the components).
- "4× chain_append reachable safe-only" FALSIFIED if S1 Rust/Node ≤ 0.55 after
  scalar cleanup (kv-tier IS the scalar cleanup — check lands in M0).
