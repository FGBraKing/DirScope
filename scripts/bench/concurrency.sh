#!/bin/bash
# 5-1 并发实验：同一棵树上按 1、2、4、8 个工作线程交替扫描，比较整次 `scan` 的耗时。
# 用法: scripts/bench/concurrency.sh <树根目录> <工作目录> [树名...]
# 默认树名：mix100k dirs200k deep262k（由 gen.mjs 生成）。
# 每轮按 1 2 4 8 的顺序各扫一次（交替测量，抵消机器负载的漂移），共 RUNS 轮（默认 5），
# 报告各档的中位数与相对 1 线程的加速比。先做一次不计入的预热。
# 判定门槛（业主确认）：暖缓存下 8 线程的吞吐比串行至少高 30%，即中位数耗时不超过串行的 77%。
# 需要 `scan --jobs` 大于 1 时走并行路径的实现（exp/concurrency 分支）。
# 半冷一轮：树闲置几分钟后，用 SKIP_WARMUP=1 RUNS=1 JOBS="<顺序>" 跑，树的第一次读数就是结果。
# 冷状态只能落在一个线程数上，所以换顺序再测一轮来对冲；半冷读数只用来回答 T-03
# （冷缓存下并发是否反而更慢），不作为门槛依据。

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

TREES=${1:?tree root required}
WORK=${2:?work directory required}
shift 2
[ $# -gt 0 ] || set -- mix100k dirs200k deep262k
JOBS=${JOBS:-"1 2 4 8"}

for tree in "$@"; do
  root=$TREES/$tree
  [ -d "$root" ] || { echo "missing tree: $root" >&2; continue; }
  home=$WORK/$tree-concurrency
  [ -e "$home" ] && rm -rf "$home"
  bench_workdir "$home"
  ds add "$root" >/dev/null
  out=$home/out
  mkdir -p "$out"

  # 用指定线程数扫一次。引擎的线程数来自命令行的 `scan --jobs`。
  scan_with() {
    bench_measure "jobs=$1 " "$out/scan-$2.txt" "$BIN" --config "$home/config.toml" --data-dir "$home/data" scan --all --jobs "$1"
  }

  # 每档线程数各记一串耗时，按空格分隔。
  times_for() {
    local jobs=$1 round
    local list=""
    for round in $(seq 1 "$RUNS"); do
      list="$list $(cat "$out/scan-r$round-j$jobs.time")"
    done
    echo "$list"
  }
  timed_scan() {
    local jobs=$1 tag=$2
    scan_with "$jobs" "$tag"
    echo "$MEASURED" >"$out/scan-$tag.time"
  }

  {
    echo "=== $tree ($(find "$root" | wc -l | tr -d ' ') entries), $RUNS rounds, warmup=${SKIP_WARMUP:+skipped} ==="
    if [ "${SKIP_WARMUP:-0}" != 1 ]; then
      scan_with 1 warmup >/dev/null
    fi
    for round in $(seq 1 "$RUNS"); do
      printf 'round %s ' "$round"
      for jobs in $JOBS; do
        timed_scan "$jobs" "r$round-j$jobs"
        printf '   '
      done
      echo
    done
    echo "--- medians ---"
    base=$(bench_median "$(times_for 1)")
    for jobs in $JOBS; do
      median=$(bench_median "$(times_for "$jobs")")
      ratio=$(awk -v a="$median" -v b="$base" 'BEGIN { printf "%.2f", b / a }')
      share=$(awk -v a="$median" -v b="$base" 'BEGIN { printf "%.0f%%", 100 * a / b }')
      echo "jobs=$jobs median=${median}s speedup=${ratio}x time=${share} of serial"
    done
    echo "gate: 8 threads need speedup >= 1.30x (time <= 77% of serial)"
  } 2>&1 | tee "$WORK/concurrency-$tree.txt"
done
