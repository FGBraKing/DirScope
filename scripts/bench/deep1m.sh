#!/bin/bash
# 生成二叉分支到第 19 层的深树 deep1m（1048575 目录 + 524288 文件，文件 64 字节），
# 并测扫描、du、list 与库体积。这是 RV-38（遍历顺序）与 RV-39（目录节点内存）的复核形态。
# 用法: scripts/bench/deep1m.sh <工作目录>
# 注意：规模很大（库文件数百 MiB），只在有足够空间的本机跑；<linux-host> 上不跑。
# 只想看深树形态的小规模读数时，用 gen.mjs 的 deep262k 加 perf.sh。

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

WORK=${1:?work directory required}
ROOT=$WORK/deep1m
NODE=${NODE:-node}
mkdir -p "$ROOT"

"$NODE" - "$ROOT" <<'NODE'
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

home=$WORK/deep1m-home
[ -e "$home" ] && rm -rf "$home"
bench_workdir "$home"
ds add "$ROOT" >/dev/null
out=$home/out
mkdir -p "$out"
{
  for i in $(seq 1 "$RUNS"); do
    # 每次扫描后库体积都可能变（保留两份快照、WAL checkpoint），逐次记录。
    bench_measure "scan#$i " "$out/scan-$i.txt" "$BIN" --config "$home/config.toml" --data-dir "$home/data" scan --all
    bench_measure "list#$i " "$out/list-$i.txt" "$BIN" --config "$home/config.toml" --data-dir "$home/data" list
    echo "db#$i $((($(stat -f %z "$home/data/dirscope.db" 2>/dev/null || stat -c %s "$home/data/dirscope.db") + 1048575) / 1048576))MiB"
  done
  bench_measure "du     " "$out/du.txt" "$DU" -sk "$ROOT"
} 2>&1 | tee "$WORK/deep1m.txt"
