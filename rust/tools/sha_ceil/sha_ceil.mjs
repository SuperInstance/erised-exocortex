#!/usr/bin/env node
// M0 JS leg (node:crypto sha256) — QB7b §1.7, prereg sha_ceil_prereg.md.
// One leg per process: node sha_ceil.mjs <bytes> <hex|raw>
import { createHash } from "node:crypto";
import os from "node:os";
const bytes = parseInt(process.argv[2], 10);
const mode = process.argv[3];
if (!bytes || !(mode === "hex" || mode === "raw")) {
  console.error("usage: sha_ceil.mjs <bytes> <hex|raw>");
  process.exit(2);
}
const iters = bytes <= 576 ? 1e6 : bytes <= 1024 ? 5e5 : bytes <= 4096 ? 2e5 : 5e3;
const nsamples = bytes <= 1024 ? 11 : 8;
const data = Buffer.alloc(bytes, 0x78);
function one() {
  const t0 = process.hrtime.bigint();
  let acc = 0;
  for (let i = 0; i < iters; i++) {
    const h = createHash("sha256").update(data);
    const out = mode === "hex" ? h.digest("hex") : h.digest();
    acc += out[0];
  }
  process.hrtime.bigint();
  return Number(process.hrtime.bigint() - t0) / iters;
}
// sanity KAT on this node
const kat = createHash("sha256").update(Buffer.alloc(0)).digest("hex");
if (kat !== "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855") {
  console.error("node KAT mismatch");
  process.exit(1);
}
for (let i = 0; i < 3; i++) one();
const t = [];
for (let i = 0; i < nsamples; i++) t.push(one());
t.sort((a, b) => a - b);
console.log(JSON.stringify({ bench: "sha_ceil", impl: "node", runtime: "node " + process.version, bytes, mode, iters, samples: nsamples, medianNs: +t[Math.floor(nsamples / 2)].toFixed(1), minNs: +t[0].toFixed(1), maxNs: +t[nsamples - 1].toFixed(1), loadavg: os.loadavg().map((x) => +x.toFixed(2)) }));
