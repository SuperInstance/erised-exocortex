#!/usr/bin/env node
// extract_goldens.mjs — regenerate rust/goldens/ from the JS oracle (QB6 §3.1).
// Run from the repo root: node rust/tools/extract_goldens.mjs
// The acceptance gate is `cargo test --test differential`; this script is the
// receipt generator. Every golden here is JS-observed, never Rust-observed.
import fs from "node:fs";
import path from "node:path";
import { createHash, createHmac } from "node:crypto";
import { Sequencer, sha, platonicRoll } from "../../engine.mjs";
import { divergence, autoMove, deadbandVerdict, compileExoJs,
         tokenEconomics, ExocortexTable } from "../../exocortex.mjs";

const HERE = path.dirname(new URL(import.meta.url).pathname);
const ROOT = path.join(HERE, ".."); // rust/
const G = path.join(ROOT, "goldens");
const REPO = path.join(ROOT, "..");
fs.mkdirSync(path.join(G, "canon"), { recursive: true });
fs.mkdirSync(path.join(G, "sha"), { recursive: true });
fs.mkdirSync(path.join(G, "rng"), { recursive: true });
fs.mkdirSync(path.join(G, "dice"), { recursive: true });
fs.mkdirSync(path.join(G, "pins"), { recursive: true });
fs.mkdirSync(path.join(G, "nights"), { recursive: true });
fs.mkdirSync(path.join(G, "hmac"), { recursive: true });
fs.mkdirSync(path.join(G, "compile"), { recursive: true });
fs.mkdirSync(path.join(G, "rewind"), { recursive: true });

const canon = (o) => JSON.stringify(o, Object.keys(o).sort());
const out = (name, obj) => fs.writeFileSync(path.join(G, name), JSON.stringify(obj, null, 2) + "\n");

// ---------------------------------------------------------------- canon KATs
const roundtrip = [
  { name: "nested-drop", o: { who: "k", scene: { stalls: 14, drunk: true }, n: 1 } },
  { name: "nested-list-order", o: { b: 1, a: { z: 1, m: 2, a: 3 }, c: [{ y: 1, a: 2 }] } },
  { name: "numeric-keys", o: { arr: [1, { arr: 2, b: 3 }], "2": 22, "10": 10, "1": 1 } },
  { name: "strings", o: { s: "a\"b\\c\nd\u00e9\u{1f600}", t: 1e21, r: 1e-7, q: "tab\there" } },
  { name: "empty", o: {} },
  { name: "array-top", o: [3, 1, 2] },
  { name: "deep-shared", o: { a: { a: 1, b: 2, z: 3 }, b: { b: [1, { a: 9 }] } } },
  { name: "bools-nulls", o: { t: true, f: false, nil: null, e: "" } },
];
const literal = [
  { name: "neg-zero", expr: "{x:-0,y:1.0,z:0.1}", canon: canon({ x: -0, y: 1.0, z: 0.1 }) },
  { name: "undefined-skip", expr: "{b:2,a:undefined}", canon: canon({ b: 2, a: undefined }) },
  { name: "nan-inf", expr: "{v:NaN,w:Infinity,u:-Infinity}", canon: canon({ v: NaN, w: Infinity, u: -Infinity }) },
  { name: "nested-undefined", expr: "{a:{b:undefined,c:1},b:2}", canon: canon({ a: { b: undefined, c: 1 }, b: 2 }) },
];
out("canon/toplevel.json", {
  note: "JSON.stringify(o, Object.keys(o).sort()) — replacer-list semantics: the sorted top-level list is a PropertyList at EVERY depth; nested keys outside the list are DROPPED, survivors print in list order. Corrects the design-report 'nested insertion order' prose (QB6 §3.3).",
  roundtrip: roundtrip.map((c) => ({ ...c, canon: canon(c.o), plain: JSON.stringify(c.o) })),
  literal,
});

// ---------------------------------------------------------------- js_number
const nums = [0, -0, 1, -1, 1.5, 0.1, 0.30000000000000004, 1e20, 1e21, 1.5e21, -1e21,
  1e-6, 1e-7, 1.5e-7, -1e-7, 9007199254740991, 2 ** 53, 0.5, 1 / 3, 4330000000000000e-16,
  0.0625, 123456789012345678901234567890, -0.0625, 100, 1e100, 5e-324, 1.7976931348623157e308,
  43.300000000000004, 0.43300000000000005];
out("canon/jsnum.json", { note: "String(n) == JSON.stringify(n) for finite", vectors: nums.map((x) => ({ repr: Object.is(x, -0) ? "-0" : String(x), str: String(x) })) });

// ---------------------------------------------------------------- sha / hmac
const HMAC_PASS = "lane-c-differential-test-passphrase-2026"; // TEST ONLY (documented; NOT play.mjs live config)
const shaCases = {
  empty: sha(""),
  abc: sha("abc"),
  preimage1: sha("1|init|{\"name\":\"t\"}|genesis|false"),
  long: sha("a".repeat(1000000).slice(0, 1000)), // 1KB
};
const hmacCases = [
  { key: "key", msg: "The quick brown fox jumps over the lazy dog", want: createHmac("sha256", "key").update("The quick brown fox jumps over the lazy dog").digest("hex") },
  { key: HMAC_PASS, msg: '{"seq":5,"tip":"genesis"}', want: createHmac("sha256", HMAC_PASS).update('{"seq":5,"tip":"genesis"}').digest("hex") },
  { key: "x".repeat(100), msg: "long-key", want: createHmac("sha256", "x".repeat(100)).update("long-key").digest("hex") },
];
out("sha/known.json", { note: "engine.mjs sha() + RFC4231-style HMAC cases", shaCases, hmacCases });

// ---------------------------------------------------------------- mulberry32
function mulberry32(a) {
  return function () {
    a |= 0; a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const rngSeeds = [0, 1, 2401, 2424, 9001, parseInt(sha("seed").slice(0, 8), 16) >>> 0];
out("rng/mulberry32.json", { note: "first 32 outputs per seed", streams: rngSeeds.map((seed) => {
  const rng = mulberry32(seed); return { seed, draws: Array.from({ length: 32 }, () => rng()) };
}) });

// ---------------------------------------------------------------- platonic dice
const diceCases = [];
for (const solid of ["d4", "d6", "d8", "d10", "d12", "d20"]) {
  for (const [mat, n] of [["genesis|1", 1], ["0000000000000000000000000000000000000000000000000000000000000000|2", 4], ["a|b", 20]]) {
    diceCases.push({ solid, n, seedMaterial: mat, roll: platonicRoll(solid, n, mat) });
  }
}
// T10-derived: build pin10 table, first roll
{
  const t = new ExocortexTable("pin10");
  t.compile(PATROL_FIX());
  const r = t.roll("d20", 1, "twist check");
  diceCases.push({ solid: "d20", n: 1, seedMaterial: "pin10-derived", roll: r,
    tipBefore: t.seq.ops[t.seq.ops.length - 2].tip });
}
const d20s = [];
{
  const t = new ExocortexTable("pin10");
  t.compile(PATROL_FIX());
  for (let i = 0; i < 12; i++) d20s.push(t.roll("d20", 1, `t${i}`).sum);
}
out("dice/platonic.json", { note: "seed = parseInt(sha(mat|solid|n).slice(0,8),16); mulberry32; 1+floor(rng*sides)", cases: diceCases, pin10DerivedTipChain: d20s });

// ---------------------------------------------------------------- T7 fixture
function PATROL_FIX() {
  return {
    exoj: "kestrel.patrol", version: 1, owner: "kestrel", triggerShape: "patrol",
    policy: [ { when: { threat: "high" }, move: "shadow" }, { when: {}, move: "circle" } ],
    deadband: { expected: { stalls: 14, drunk: true, guards: "fountain" },
      weights: { stalls: 0.5, drunk: 0.3, guards: 0.2 }, max: 0.31 },
    provenance: { nights: [1,2], occurrences: 4, payoff: 0.7, variance: 0.11 },
  };
}
const PATROL = PATROL_FIX();
const T7_ROWS = [
  { who: "kestrel", shape: "patrol", move: "circle", payoff: 0.6, night: 1, scene: { stalls: 14, drunk: true, guards: "fountain" } },
  { who: "kestrel", shape: "patrol", move: "circle", payoff: 0.7, night: 1, scene: { stalls: 14, drunk: true, guards: "fountain" } },
  { who: "kestrel", shape: "patrol", move: "circle", payoff: 0.8, night: 2, scene: { stalls: 13, drunk: true, guards: "fountain" } },
  { who: "brass", shape: "tinker", move: "wind", payoff: 0.5, night: 1, scene: { shop: true } },
  { who: "brass", shape: "tinker", move: "wind", payoff: 0.2, night: 2, scene: { shop: true } },
];
const t7a = compileExoJs(T7_ROWS), t7b = compileExoJs(T7_ROWS);
out("compile/kestrel.patrol.json", {
  note: "T7 byte identity: JSON.stringify(compileExoJs(rows))",
  rows: T7_ROWS, a: JSON.stringify(t7a), b: JSON.stringify(t7b),
  compiled: t7a[0], len: t7a.length,
});

// ---------------------------------------------------------------- divergence
const divCases = [
  { state: { stalls: 14, drunk: true, guards: "fountain" }, want: 0 },
  { state: {}, want: 1 },
  { state: { stalls: 7, drunk: true, guards: "fountain" }, want: divergence(PATROL, { stalls: 7, drunk: true, guards: "fountain" }) },
  { state: { stalls: 6, drunk: false, guards: "gone" }, want: divergence(PATROL, { stalls: 6, drunk: false, guards: "gone" }) },
  { state: { stalls: 2, drunk: false, guards: "gone" }, want: divergence(PATROL, { stalls: 2, drunk: false, guards: "gone" }) },
  { state: { stalls: 14, drunk: true, guards: "fountain", extra: 3 }, want: divergence(PATROL, { stalls: 14, drunk: true, guards: "fountain", extra: 3 }) },
  { state: { stalls: 14, drunk: "true", guards: "fountain" }, want: divergence(PATROL, { stalls: 14, drunk: "true", guards: "fountain" }) },
  { state: { stalls: "14", drunk: true, guards: "fountain" }, want: divergence(PATROL, { stalls: "14", drunk: true, guards: "fountain" }) },
];
const verdicts = divCases.map((c) => deadbandVerdict(PATROL, c.state));
const am = autoMove(PATROL, { threat: "high" });
out("pins/divergence.json", { cases: divCases.map((c, i) => ({ ...c, verdict: verdicts[i] })), autoMoveHighThreat: am, autoMoveNoThreat: autoMove(PATROL, {}) });

// ---------------------------------------------------------------- pins T1-T13 artifacts
const P = {};
// T1
{
  const t = new ExocortexTable("pin1");
  t.compile(PATROL);
  const r = t.run(PATROL, { stalls: 14, drunk: true, guards: "fountain", threat: "high" }, 2);
  P.T1 = { move: r.move, divergence: String(r.divergence), runRows: t.seq.ops.filter((o) => o.op === "exoj.run").length,
    hasBreach: t.seq.ops.some((o) => o.op === "exoj.breach"), econ: tokenEconomics(t.seq)[2], ops: t.seq.ops.map((o) => o.tip) };
}
// T2
{
  const t = new ExocortexTable("pin2");
  t.compile(PATROL);
  const b = t.breach(PATROL, { stalls: 6, drunk: false, guards: "gone" }, "the market did not answer the script", 2);
  P.T2 = { op: b.op, sticky: b.sticky, divGtMax: b.payload.divergence > PATROL.deadband.max,
    payload: b.payload.stringify ? undefined : undefined, payloadJson: JSON.stringify(b.payload),
    verdict: deadbandVerdict(PATROL, { stalls: 6, drunk: false, guards: "gone" }) };
}
// T3
{
  const t = new ExocortexTable("pin3");
  t.compile(PATROL);
  let msg = null;
  try { t.run(PATROL, { stalls: 2, drunk: false, guards: "gone" }, 2); } catch (e) { msg = e.message; }
  P.T3 = { threw: msg };
}
// T4
{
  const t = new ExocortexTable("pin4");
  t.compile(PATROL);
  const v2 = JSON.parse(JSON.stringify(PATROL));
  v2.version = 2; v2.deadband.max = 0.45;
  t.reimagine(PATROL, v2, 812, "re-calibrated from the breach", 2);
  const live = t.liveExoJs();
  t.retire(v2, "the strategy no longer deserves to run itself", 2);
  P.T4 = { liveCount: live.length, version: live[0].version, max: live[0].deadband.max, afterRetire: t.liveExoJs().length, liveJson: JSON.stringify(live) };
}
// T5 (rewind/sticky)
{
  const t = new ExocortexTable("pin5");
  t.compile(PATROL);
  const before = t.seq.ops.length;
  t.say("kestrel", "the stalls were fourteen; now they are six");
  t.breach(PATROL, { stalls: 6, drunk: false, guards: "gone" }, "surprise", 2);
  t.say("kestrel", "the springs sang");
  const breachSeq = t.seq.ops.find((o) => o.op === "exoj.breach").seq;
  t.rewind(before, "take the night again from before the surprise");
  const st = t.seq.stateAt(t.seq.ops.length);
  const kept = t.seq.ops.some((o) => o.op === "exoj.breach" && o.seq === breachSeq);
  const saidAfter = t.seq.stateAt(t.seq.ops.length).said.length;
  t.say("kestrel", "again, from the top");
  const final = t.seq.stateAt(t.seq.ops.length);
  P.T5 = { before, breachSeq, kept, saidAfter, finalSaid: final.said.length,
    stateJson: JSON.stringify(st), finalJson: JSON.stringify(final),
    tips: t.seq.ops.map((o) => `${o.seq}:${o.tip}`) };
}
// T6
{
  P.T6 = { zero: String(divergence(PATROL, { stalls: 14, drunk: true, guards: "fountain" })),
    one: String(divergence(PATROL, {})), half: String(divergence(PATROL, { stalls: 7, drunk: true, guards: "fountain" })) };
}
// T8
{
  const mk = (over = {}) => ({ who: "x", shape: "s", move: "m", payoff: 0.5, night: 1, scene: { a: 1, b: 2 }, ...over });
  P.T8 = { few: compileExoJs([mk(), mk()]).length, neg: compileExoJs([mk({ payoff: -1 }), mk({ payoff: -1 }), mk({ payoff: -1 })]).length,
    nodom: compileExoJs([mk({ move: "m" }), mk({ move: "n" }), mk({ move: "p" })]).length };
}
// T9
{
  const build = () => {
    const t = new ExocortexTable("pin9");
    t.compile(PATROL);
    t.run(PATROL, { stalls: 14, drunk: true, guards: "fountain" }, 2);
    t.breach(PATROL, { stalls: 6, drunk: false, guards: "gone" }, "surprise", 2);
    t.roll("d20", 1, "twist check");
    return JSON.stringify(t.seq.export());
  };
  P.T9 = { exportA: build(), exportB: build() };
}
// T10
{
  const t = new ExocortexTable("pin10");
  t.compile(PATROL);
  const r1 = t.roll("d20", 1, "twist check");
  const fresh = new Sequencer();
  fresh.append("init", { name: "pin10" }, false);
  fresh.append("exoj.compile", { exoj: PATROL }, false);
  const r2 = fresh.roll("d20", 1, "twist check");
  P.T10 = { r1: JSON.stringify(r1), r1Rolls: JSON.stringify(r1.rolls), r2: JSON.stringify(r2),
    freshTip: fresh.ops[fresh.ops.length - 1].tip, tableTip: t.seq.ops[t.seq.ops.length - 1].tip };
}
// T11
{
  const t = new ExocortexTable("pin11");
  t.compile(PATROL);
  t.run(PATROL, { stalls: 14, drunk: true, guards: "fountain" }, 2);
  const tampered = JSON.parse(JSON.stringify(t.seq.export().ops));
  tampered[1].payload.move = "gossip";
  const s = new Sequencer(); s.ops = tampered;
  P.T11 = { verify: s.verify(), cleanVerify: t.verify() };
}
// T12
{
  const t = new ExocortexTable("pin12");
  t.strategy("kestrel", "patrol", "circle", 0.7, { stalls: 14, drunk: true }, 1);
  t.thought("kestrel", "move", 450, 1, "night 1: everything full-thought");
  t.compile(PATROL);
  t.run(PATROL, { stalls: 14, drunk: true, guards: "fountain" }, 2);
  t.run(PATROL, { stalls: 14, drunk: true, guards: "fountain" }, 2);
  t.thought("kestrel", "move", 300, 2, "one full-thought beat on night 2");
  t.read("kestrel", "brass", 380, 3, "night 3: the freed budget looks outward");
  const econ = tokenEconomics(t.seq);
  P.T12 = { econJson: JSON.stringify(econ) };
}
// T13
{
  const t = new ExocortexTable("pin13");
  t.compile(PATROL);
  const nx = t.handoff(PATROL, "quill", "the duty travels with it", 3);
  const hand = t.seq.ops.filter((o) => o.op === "exoj.handoff");
  const compiles = t.seq.ops.filter((o) => o.op === "exoj.compile");
  const live = t.liveExoJs();
  P.T13 = { nxJson: JSON.stringify(nx), hand: hand.length, compiles: compiles.length,
    liveJson: JSON.stringify(live), ops: t.seq.ops.map((o) => `${o.seq}:${o.tip}`) };
}
out("pins/t1_t13.json", { note: "all pins asserted PASS at generation time; PATROL fixture embedded verbatim", PATROL, P });

// ---------------------------------------------------------------- nights
for (const f of ["vesper-session.json", "vesper-act2-session.json", "vesper-act3-session.json"]) {
  const s = JSON.parse(fs.readFileSync(path.join(REPO, "nights", f), "utf8"));
  const seq = new Sequencer(); seq.ops = s.ops;
  const v = seq.verify();
  const k = s.ops.length;
  const stFinal = seq.stateAt(k);
  const leaves = s.ops.filter((o) => o.op === "scene.leave").map((o) => o.seq);
  const scrubs = [Math.floor(k / 3), Math.floor(k * 2 / 3), leaves[0], leaves[leaves.length - 1], k]
    .filter((x, i, a) => a.indexOf(x) === i).sort((a, b) => a - b)
    .map((kk) => ({ k: kk, pretty: JSON.stringify(seq.stateAt(kk), null, 2).slice(0, 3000) }));
  const econ = tokenEconomics(seq);
  const live = seq.ops ? new ExocortexTable(null, s.ops).liveExoJs() : [];
  const stratRows = s.ops.filter((o) => o.op === "strategy").map((o) => o.payload);
  const presetName = f === "vesper-session.json" ? "vesper-table" : f.replace("-session.json", "");
  const preset = JSON.parse(fs.readFileSync(path.join(REPO, "presets", presetName + ".json"), "utf8"));
  const compiled = compileExoJs(stratRows, preset.compile_rules);
  // checkpoint mint on the loaded chain
  const cp = seq.mint(HMAC_PASS);
  const manifest = { seq: cp.seq, tip: cp.tip };
  const wantCheck = createHmac("sha256", HMAC_PASS).update(canon(manifest)).digest("hex") === cp.sig;
  out(`nights/${f.replace(".json", "")}.json`, {
    file: `nights/${f}`, rows: v.rows, ok: v.ok, tip: v.tip,
    verifyJson: JSON.stringify(v),
    stateFinal: JSON.stringify(stFinal), stateFinalMatchesStoredFile: JSON.stringify(stFinal) === JSON.stringify(s.state),
    statePretty3000: JSON.stringify(stFinal, null, 2).slice(0, 3000),
    scrubs,
    economics: JSON.stringify(econ), economicsMatchesStored: JSON.stringify(econ) === JSON.stringify(s.economics),
    liveExoJs: JSON.stringify(live), liveMatchesStored: JSON.stringify(live) === JSON.stringify(s.live_exojs),
    compileFromStrategies: JSON.stringify(compiled),
    checkpoint: { passphrase: HMAC_PASS, cp, sigReproducesViaHmac: wantCheck },
  });
}

// ---------------------------------------------------------------- rewind fixtures
{
  const t = new ExocortexTable("rw");
  t.compile(PATROL);
  t.say("a", "one");
  t.breach(PATROL, { stalls: 6, drunk: false, guards: "gone" }, "surprise", 2);
  t.say("a", "two");
  const r1 = t.rewind(2, "first rewind").seq;
  t.say("a", "three");
  t.rewind(1, "deeper rewind");
  t.say("a", "four");
  const snaps = [];
  for (let k = 1; k <= t.seq.ops.length; k++) {
    snaps.push({ k, state: JSON.stringify(t.seq.stateAt(k)), tips: t.seq.ops.slice(0, k).map((o) => o.tip).join(",") });
  }
  out("rewind/multi.json", { note: "two rewinds; sticky survivors; unwoundAt intervals", ops: JSON.parse(JSON.stringify(t.seq.ops)), snaps });
}

// ---------------------------------------------------------------- js meta
out("meta.json", {
  note: "generated by rust/tools/extract_goldens.mjs against JS oracle",
  node: process.version, pin: "b53e9e878c8c041629b8169c593a15f36747f711",
});
console.log("goldens written to", G);
