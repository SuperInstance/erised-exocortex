# Lane C benchmark pre-registration (QB6 §4.1 / arena law)

Pre-registered 2026-12-31 17:0x AKST on Thor, BEFORE any Rust perf measurement.
Method: same workloads JS-first (Node v22.23.4, `rust/tools/bench_js.mjs`) then
Rust release (`erised-exocortex bench`), same iteration counts, same box,
`taskset`-pinned to cores 4-11 where available. CPU governor NOT pinned
(requires root; passwordless sudo out of scope) — tenancy label instead:
loadavg recorded before/after each measurement block; loadavg > 8 = contended;
no claim is made from a contended block. Bursts kept <= 90 s per side.

| # | Bench | Workload | Rounds (warmup 1st) | Claim basis |
|---|---|---|---|---|
| B1 | `night_replay` | read 3 night files -> parse -> verify + state_at + token_economics | 10 (JS+Rust) | wall-time median, JS vs Rust; also Rust 3-file parallel via std::thread::scope vs Rust sequential |
| B2 | `append_throughput` | fresh Sequencer + 1e5 appends of a typical strategy payload | 3 (JS+Rust) | ops/sec median |
| B3 | `divergence_scan` | 1e6 deadbandVerdict on PATROL fixture, cycling 4 states | 3 (JS+Rust) | verdicts/sec median |
| B4 | `compile_exojs` | compileExoJs(T7 rows) x 1e5 | 3 (JS+Rust) | compiles/sec median |

Excluded (pre-declared): io_uring, GPU (QB6 §4.5 witnessed-no), mmap goldens
(NB tiny), rayon (not vendored — std::thread::scope only). No speedup claim is
attached to any bench that shows Rust < 1.0x JS; port identity is the gate,
perf is the receipt.
