#!/bin/bash
# 计量准确性：生成带内容、稀疏文件与硬链接的树，与 find、du 对照。
# 用法: scripts/bench/accuracy.sh <工作目录>
# 期望：文件 2301（2000 个带内容、200 个稀疏、源文件加 100 个硬链接），目录 41，
# 合计的分配大小等于 "du bytes"，逻辑大小约 200 GiB（稀疏文件的逻辑大小完整计入）。

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

WORK=${1:?work directory required}
ROOT=$WORK/accuracy
# 树只归本脚本所有，重跑时重新生成，结果才可复现。
[ -e "$ROOT" ] && rm -rf "$ROOT"
mkdir -p "$ROOT/data"

for d in $(seq 1 40); do
  dir=$ROOT/data/d$d
  mkdir -p "$dir"
  for f in $(seq 1 50); do
    dd if=/dev/zero of="$dir/f$f.txt" bs=1024 count=1 status=none
  done
done

for s in $(seq 1 200); do
  dd if=/dev/zero of="$ROOT/data/sparse$s.bin" bs=1 count=0 seek=1073741824 status=none
done

dd if=/dev/zero of="$ROOT/data/source.txt" bs=1024 count=1 status=none
for h in $(seq 1 100); do
  ln "$ROOT/data/source.txt" "$ROOT/data/hard$h.txt"
done

home=$WORK/accuracy-home
[ -e "$home" ] && rm -rf "$home"
bench_workdir "$home"
ds add "$ROOT/data" >/dev/null
ds scan --all >/dev/null

{
  echo "files: $(find "$ROOT/data" -type f | wc -l | tr -d ' ')"
  echo "dirs: $(find "$ROOT/data" -type d | wc -l | tr -d ' ')"
  echo "du bytes: $(( $("${DU}" -sk "$ROOT/data" | cut -f1) * 1024 ))"
  echo "--- list ---"
  ds list
  echo "--- report --depth 1 (first 3 lines) ---"
  ds report --depth 1 | head -3
  echo "--- report --json (size fields) ---"
  ds report --depth 1 --json | grep -o '"[a-z_]*size[a-z_]*": *[0-9]*' | sort -u
} 2>&1 | tee "$WORK/accuracy.txt"
