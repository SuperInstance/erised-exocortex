#!/usr/bin/env node
// bench_js.mjs — JS baseline measurement for Lane C benches (pre-registered in
// bench_prereg.md). Run FIRST, before any Rust perf claim. Node 22 on Thor.
import fs from "node:fs";
import path from "node:path";
import { Sequencer } from "../../engine.mjs";
import { deadbandVerdict, compileExoJs, tokenEconomics } from "../../exocortex.mjs";

const ROOT = path.join(path.dirname(new URL(import.meta.url).pathname), "..", "..");
const NIGHTS = ["nights/vesper-session.json", "nights/vesper-act2-session.json", "nights/vesper-act3-session.json"];

function bench(name, iters, fn) {
  const times = [];
  for (let i = 0; i < iters; i++) {
    const t0 = process.hrtime.bigint();
    fn(i);
    times.push(Number(process.hrtime.bigint() - t0) / 1e6);
  }
  times.sort((a, b) => a - b);
  const med = times[Math.floor(times.length / 2)];
  console.log(JSON.stringify({ bench: name, runtime: "node " + process.version, iters, medianMs: +med.toFixed(3), minMs: +times[0].toFixed(3), maxMs: +times.at(-1).toFixed(3) }));
}

// B1 night_replay
const texts = NIGHTS.map((f) => fs.readFileSync(path.join(ROOT, f), "utf8"));
bench("night_replay", 10, () => {
  for (const txt of texts) {
    const s = JSON.parse(txt);
    const seq = new Sequencer();
    seq.ops = s.ops;
    seq.verify();
    seq.stateAt(s.ops.length);
    tokenEconomics(seq);
  }
});

// B2 append_throughput
const sample = JSON.parse(texts[0]).ops.find((o) => o.op === "strategy").payload;
bench("append_throughput", 3, () => {
  const seq = new Sequencer();
  seq.append("init", { name: "bench" }, {});
  for (let i = 0; i < 1e5; i++) seq.append("strategy", sample, {});
});

// B3 divergence_scan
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
bench("divergence_scan", 3, () => {
  for (let i = 0; i < 1e6; i++) deadbandVerdict(PATROL, states[i & 3]);
});

// B4 compile_exojs
const T7 = [
  { who: "kestrel", shape: "patrol", move: "circle", payoff: 0.6, night: 1, scene: { stalls: 14, drunk: true, guards: "fountain" } },
  { who: "kestrel", shape: "patrol", move: "circle", payoff: 0.7, night: 1, scene: { stalls: 14, drunk: true, guards: "fountain" } },
  { who: "kestrel", shape: "patrol", move: "circle", payoff: 0.8, night: 2, scene: { stalls: 13, drunk: true, guards: "fountain" } },
  { who: "brass", shape: "tinker", move: "wind", payoff: 0.5, night: 1, scene: { shop: true } },
  { who: "brass", shape: "tinker", move: "wind", payoff: 0.2, night: 2, scene: { shop: true } },
];
bench("compile_exojs", 3, () => {
  for (let i = 0; i < 1e5; i++) compileExoJs(T7);
});
const os = await import("node:os");
console.log(JSON.stringify({ loadavg: os.loadavg().map((x) => +x.toFixed(2)), cpus: os.cpus().length }));
