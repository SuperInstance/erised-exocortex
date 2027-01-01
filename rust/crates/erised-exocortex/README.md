# erised-exocortex

Autopilot layer over [`erised-seq`](../erised-seq): ExoJ divergence,
deadband verdicts, the ExoJ compiler, token economics, and HMAC checkpoints —
a byte-exact Rust port of `exocortex.mjs` from
[`SuperInstance/erised-exocortex`](https://github.com/SuperInstance/erised-exocortex)
(JS remains the oracle).

Laws reproduced (QB6 design §1.2): breach iff `d > deadband.max` (strict);
receipted divergence `Math.round(d*1000)/1000` and the rounded value is what
gets hashed; compiler variance `round(mean sq * 1e4)/1e4`,
`max = clamp(2*sqrt(variance)+0.1, 0.15, 0.6)` rounded to 2 decimals; T7
byte identity (double-run produces identical bytes).

## CLI

```
erised-exocortex verify <session.json>
erised-exocortex verify-nights <a.json> [b.json ...]   # parallel lanes
erised-exocortex scrub <session.json> [seq]
erised-exocortex economics <session.json>
erised-exocortex mint <session.json> <passphrase>
```

Replay is OPS only — `call_log`/`referee_log` are not chain material.

Zero external dependencies (`erised-seq` path dep). `#![forbid(unsafe_code)]`.
MSRV 1.75. Conformance: `cargo test --test differential` against JS goldens;
pins T1–T13 all green.

License: MIT
