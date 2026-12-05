#!/bin/bash
# 性能树的扫描、du、list、report 基准。
# 用法: scripts/bench/perf.sh <树根目录> <工作目录> [树名...]
# 树由 gen.mjs 生成；不给树名时跑 wide100k tree1m dirs200k hl50k。
# 每棵树一个独立的工作目录（配置、清单、数据库都在里面），互不串扰。
# 先做一次不计入的预热，再与 du 交替测 RUNS 轮（默认 3），报告各轮与中位数。
# 二进制默认取仓库的 target/release/dirscope，DIRSCOPE=<绝对路径> 可覆盖。
# 默认不传 --jobs，用配置解析出的线程数；JOBS=<数字> 可固定线程数（串行对照用 JOBS=1）。

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

TREES=${1:?tree root required}
WORK=${2:?work directory required}
shift 2
[ $# -gt 0 ] || set -- wide100k tree1m dirs200k hl50k

scan_args=(scan --all)
[ -z "${JOBS:-}" ] || scan_args+=(--jobs "$JOBS")

# 条目数可预先算好，避免 `find | wc -l` 在几十万条目的树上长时间占用沙箱文件通道。
entry_count() {
  if [ -n "${ENTRIES:-}" ]; then echo "$ENTRIES"; else find "$1" | wc -l | tr -d ' '; fi
}

file_size() {
  stat -f %z "$1" 2>/dev/null || stat -c %s "$1"
}

for tree in "$@"; do
  root=$TREES/$tree
  [ -d "$root" ] || { echo "missing tree: $root" >&2; continue; }
  # 工作目录只归本脚本所有，重跑时从干净的状态开始。
  home=$WORK/$tree
  [ -e "$home" ] && rm -rf "$home"
  bench_workdir "$home"
  ds add "$root" >/dev/null

  out=$home/out
  mkdir -p "$out"
  {
    echo "=== $tree (jobs=${JOBS:-default}) ==="
    echo "entries: $(entry_count "$root")"
    bench_measure "warmup           " "$out/warmup.txt" "$BIN" --config "$home/config.toml" --data-dir "$home/data" "${scan_args[@]}"
    scans=""
    dus=""
    for i in $(seq 1 "$RUNS"); do
      bench_measure "scan#$i           " "$out/scan-$i.txt" "$BIN" --config "$home/config.toml" --data-dir "$home/data" "${scan_args[@]}"
      scans="$scans $MEASURED"
      bench_measure "du#$i             " "$out/du-$i.txt" "$DU" -sk "$root"
      dus="$dus $MEASURED"
    done
    echo "median scan $(bench_median "$scans")s   median du $(bench_median "$dus")s   ratio $(awk -v a="$(bench_median "$scans")" -v b="$(bench_median "$dus")" 'BEGIN { printf "%.2f", a / b }')"
    echo "db $((($(file_size "$home/data/dirscope.db") + 1048575) / 1048576))MiB"
    bench_measure "list             " "$out/list.txt" "$BIN" --config "$home/config.toml" --data-dir "$home/data" list
    bench_measure "report --depth 1 " "$out/report.txt" "$BIN" --config "$home/config.toml" --data-dir "$home/data" report --depth 1
    bench_measure "report (full)    " "$out/report-full.txt" "$BIN" --config "$home/config.toml" --data-dir "$home/data" report
  } 2>&1 | tee "$WORK/perf-$tree.txt"
done
