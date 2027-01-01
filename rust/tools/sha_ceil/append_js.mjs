#!/usr/bin/env node
// M0 S6 JS leg: erised B2 append workload, 1 warmup + 5 samples (prereg).
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { Sequencer } from "../../../engine.mjs";
const ROOT = path.join(path.dirname(new URL(import.meta.url).pathname), "..", "..", "..");
const s = JSON.parse(fs.readFileSync(path.join(ROOT, "nights/vesper-session.json"), "utf8"));
const sample = s.ops.find((o) => o.op === "strategy").payload;
function one() {
  const t0 = process.hrtime.bigint();
  const seq = new Sequencer();
  seq.append("init", { name: "bench" }, {});
  for (let i = 0; i < 1e5; i++) seq.append("strategy", sample, {});
  return Number(process.hrtime.bigint() - t0) / 1e6;
}
one(); // warmup
const ms = [];
for (let i = 0; i < 5; i++) ms.push(+one().toFixed(1));
const sorted = [...ms].sort((a, b) => a - b);
console.log(JSON.stringify({ bench: "append_js", runtime: "node " + process.version, rows: 100000, medianMs: sorted[Math.floor(sorted.length / 2)], samples: ms, loadavg: os.loadavg().map((x) => +x.toFixed(2)) }));
