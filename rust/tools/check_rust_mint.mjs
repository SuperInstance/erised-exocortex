#!/usr/bin/env node
// check_rust_mint.mjs — gate 6 (reverse direction): the JS oracle verifies the
// Rust-minted checkpoint signatures. Input: {passphrase, mints:[{file, cp}]}
// Output artifact: goldens/hmac/rust_mint_js_verified.json
import fs from "node:fs";
import path from "node:path";
import { Sequencer } from "../../engine.mjs";

const HERE = path.dirname(new URL(import.meta.url).pathname);
const inp = JSON.parse(fs.readFileSync(process.argv[2] ?? path.join(HERE, "rust_mints.json"), "utf8"));
const results = [];
for (const m of inp.mints) {
  const s = JSON.parse(fs.readFileSync(path.join(HERE, "..", "..", m.file), "utf8"));
  const seq = new Sequencer();
  seq.ops = s.ops;
  const v = Sequencer.verifyCheckpoint(m.cp, inp.passphrase);
  results.push({ file: m.file, jsVerify: v, cp: m.cp, tipMatchesChain: v.ok && seq.verify().tip === m.cp.tip });
}
const out = {
  note: "RUST-minted checkpoint fixtures verified by the JS oracle (node " + process.version + ") via engine.mjs verifyCheckpoint — reverse direction of gate 6. Regenerate: rust/target/release/erised-exocortex mint <night> <pass> -> rust/tools/rust_mints.json, then run this script.",
  passphrase: inp.passphrase,
  results,
};
fs.writeFileSync(path.join(HERE, "..", "goldens", "hmac", "rust_mint_js_verified.json"), JSON.stringify(out, null, 2) + "\n");
console.log(JSON.stringify(results.map((r) => ({ file: r.file, ok: r.jsVerify.ok, tip: r.tipMatchesChain }))));
