#!/usr/bin/env bash
# M0 runner — QB7b §1.7 order: JS legs first, then Rust. taskset 4-11 both sides.
# Tenancy stamp (load1 + thor_math resident) before AND after every leg.
set -u
NODE=~/.nvm/versions/node/v22.23.4/bin/node
HERE="$(cd "$(dirname "$0")" && pwd)"
SHA=~/fleet-handoff/data/m0-sha-ceil.jsonl
BIN="$HERE/target/release/sha-ceil"
ten() { echo "TENANCY $(date +%H:%M:%S) load1=$(cut -d' ' -f1 /proc/loadavg) thor_math=$(pgrep -c -f thor_math_queue.py || true)"; }
{
  ten
echo '=== JS legs ==='
for b in 64 163 256 320 576 1024 4096 65536; do
  for m in hex raw; do
    echo "LEG node $b $m"; ten
    taskset -c 4-11 "$NODE" "$HERE/sha_ceil.mjs" "$b" "$m"
    ten
  done
done
echo '=== S4 hex-only (rust) ==='
taskset -c 4-11 "$BIN" hexonly
echo '=== Rust legs ==='
for b in 64 163 256 320 576 1024 4096 65536; do
  for imp in erised kv; do
    for m in raw hex; do
      echo "LEG $imp $b $m"; ten
      taskset -c 4-11 "$BIN" leg "$imp" "$b" "$m"
      ten
    done
  done
done
echo '=== S6 append (JS then Rust) ==='
echo LEG append_js; ten
taskset -c 4-11 "$NODE" "$HERE/append_js.mjs"
ten
echo LEG append_rust; ten
taskset -c 4-11 "$BIN" append "$HERE/../../.."
ten
} 2>&1 | tee "$SHA"
