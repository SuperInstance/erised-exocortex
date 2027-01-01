#!/usr/bin/env node
// O1 re-bench JS baseline (prereg: fleet-handoff/reports/m0-o1-perf.md).
// B3 shape from bench_js.mjs (fixture byte-identical), 1 warmup + 5 samples.
import os from "node:os";
import { deadbandVerdict } from "../../exocortex.mjs";

const PATROL = {
  exoj: "kestrel.patrol", version: 1, owner: "kestrel", triggerShape: "patrol",
  policy: [{ when: { threat: "high" }, move: "shadow" }, { when: {}, move: "circle" }],
  deadband: { expected: { stalls: 14, drunk: true, guards: "fountain" }, weights: { stalls: 0.5, drunk: 0.3, guards: 0.2 }, max: 0.31 },
  provenance: { nights: [1, 2], occurrences: 4, payoff: 0.7, variance: 0.11 },
};
const states = [
  { stalls: 14, drunk: true, guards: "fountain" },
  { stalls: 7, drunk: true, guards: "fountain" },
  { stalls: 6, drunk: false, guards: "gone" },
  { stalls: 20, drunk: true, guards: "counter", threat: "high" },
];
function one() {
  const t0 = process.hrtime.bigint();
  let acc = 0;
  for (let i = 0; i < 1e6; i++) acc += deadbandVerdict(PATROL, states[i & 3]).divergence;
  const ms = Number(process.hrtime.bigint() - t0) / 1e6;
  if (acc === 123456789) console.log("x"); // anchor the result
  return +ms.toFixed(3);
}
one(); // warmup
const t = [];
for (let i = 0; i < 5; i++) t.push(one());
const s = [...t].sort((a, b) => a - b);
console.log(JSON.stringify({ bench: "divergence_scan", runtime: "node " + process.version, iters: 1e6, samples: 5, medianMs: s[2], minMs: s[0], maxMs: s.at(-1), loadavg: os.loadavg().map((x) => +x.toFixed(2)) }));
