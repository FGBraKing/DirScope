#!/bin/bash
# 按 docs/reviews/2026-12-05-benchmark.md 第 11 章的用途重写，原件未保存。
# 用法: scripts/bench/accuracy.sh <工作目录>

set -u
WORK=${1:?work directory required}
BIN=${DIRSCOPE:-<repo>/target/release/dirscope}
ROOT="$WORK/accuracy"
mkdir -p "$ROOT/data"

for d in $(seq 1 40); do
  dir="$ROOT/data/d$d"
  mkdir -p "$dir"
  for f in $(seq 1 50); do
    /usr/bin/dd if=/dev/zero of="$dir/f$f.txt" bs=1024 count=1 status=none
  done
done

for s in $(seq 1 200); do
  /usr/bin/dd if=/dev/zero of="$ROOT/data/sparse$s.bin" bs=1 count=0 seek=1073741824 status=none
done

/usr/bin/dd if=/dev/zero of="$ROOT/data/source.txt" bs=1024 count=1 status=none
for h in $(seq 1 100); do
  /bin/ln "$ROOT/data/source.txt" "$ROOT/data/hard$h.txt"
done

DATA="$ROOT/dirscope-data"
mkdir -p "$DATA"
"$BIN" --data-dir "$DATA" add "$ROOT/data" >/dev/null 2>&1
"$BIN" --data-dir "$DATA" scan --all >/dev/null 2>&1

{
  echo "files: $(/usr/bin/find "$ROOT/data" -type f | /usr/bin/wc -l)"
  echo "dirs: $(/usr/bin/find "$ROOT/data" -type d | /usr/bin/wc -l)"
  echo "du: $(/usr/bin/du -sk "$ROOT/data")"
  "$BIN" --data-dir "$DATA" list
  "$BIN" --data-dir "$DATA" report --depth 1 | head -3
} | tee "$WORK/accuracy.txt"
