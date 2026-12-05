#!/bin/bash
# 按 docs/reviews/2026-12-05-benchmark.md 第 11 章的用途重写，原件未保存。
# 用法: scripts/bench/perf.sh <树根目录> <工作目录>
# 工作目录需有已构建好的 release 二进制：DIRSCOPE=<绝对路径> 可覆盖默认位置。

set -u
TREES=${1:?tree root required}
WORK=${2:?work directory required}
BIN=${DIRSCOPE:-<repo>/target/release/dirscope}
TIME=/usr/bin/time
DU=/usr/bin/du

mkdir -p "$WORK"
for tree in wide100k tree1m dirs200k hl50k; do
  root="$TREES/$tree"
  [ -d "$root" ] || { echo "missing tree: $root" >&2; continue; }
  data="$WORK/$tree-data"
  mkdir -p "$data"
  "$BIN" --data-dir "$data" add "$root" >/dev/null 2>&1
  {
    echo "=== $tree ==="
    echo "--- scan ---"
    $TIME -p "$BIN" --data-dir "$data" scan --all 2>&1
    echo "--- du ---"
    $TIME -p "$DU" -sk "$root" 2>&1
    echo "--- list ---"
    $TIME -p "$BIN" --data-dir "$data" list 2>&1
    echo "--- report ---"
    $TIME -p "$BIN" --data-dir "$data" report --depth 1 2>&1 | tail -3
  } | tee "$WORK/perf-$tree.txt"
done
