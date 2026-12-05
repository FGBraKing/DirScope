#!/bin/bash
# 按 docs/reviews/2026-12-05-benchmark.md 第 11 章的用途重写，原件未保存。
# 生成二叉分支到第 19 层的深树（1048575 目录 + 524288 文件），并测扫描、du、list。
# 用法: scripts/bench/deep1m.sh <工作目录>
# 注意：规模很大，只在有足够空间的本机跑；<linux-host> 上不跑。

set -u
WORK=${1:?work directory required}
BIN=${DIRSCOPE:-<repo>/target/release/dirscope}
ROOT="$WORK/deep1m"
mkdir -p "$ROOT"

node - "$ROOT" <<'NODE'
const fs = require("fs");
const path = require("path");
const root = process.argv[2];
let level = [root];
for (let depth = 1; depth <= 19; depth++) {
  const next = [];
  for (const parent of level) {
    for (const name of ["a", "b"]) {
      const dir = path.join(parent, name);
      fs.mkdirSync(dir);
      next.push(dir);
      if (depth === 19) fs.writeFileSync(path.join(dir, "f.txt"), Buffer.alloc(64));
    }
  }
  level = next;
}
console.log(`deep1m generated: ${level.length} leaves`);
NODE

DATA="$WORK/deep1m-data"
mkdir -p "$DATA"
"$BIN" --data-dir "$DATA" add "$ROOT" >/dev/null 2>&1
{
  echo "=== deep1m scan ==="
  /usr/bin/time -p "$BIN" --data-dir "$DATA" scan --all 2>&1
  echo "=== du ==="
  /usr/bin/time -p /usr/bin/du -sk "$ROOT" 2>&1
  echo "=== list ==="
  /usr/bin/time -p "$BIN" --data-dir "$DATA" list 2>&1
} | tee "$WORK/deep1m.txt"
