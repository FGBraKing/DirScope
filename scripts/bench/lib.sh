#!/bin/bash
# 基准脚本的公共函数：定位二进制、隔离运行、计时并读峰值内存。
# 由 perf.sh、deep1m.sh、accuracy.sh 通过 source 引入，不单独执行。
#
# 隔离约定：每棵树一个工作目录，配置、清单、数据库、日志都在其中，
# 不读写用户平台默认的配置目录（NFR-D-02）。

set -u

# 仓库根目录按脚本自身位置推算，换机器不用改。
DIRSCOPE_REPO=${DIRSCOPE_REPO:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}
BIN=${DIRSCOPE:-$DIRSCOPE_REPO/target/release/dirscope}
TIME=${TIME:-/usr/bin/time}
DU=${DU:-/usr/bin/du}
RUNS=${RUNS:-3}

# 建立 $WORK_DIR：其中 config.toml 为空文件（全部用默认配置），data/ 为数据目录。
# 用法: bench_workdir <工作目录>
bench_workdir() {
  WORK_DIR=$1
  mkdir -p "$WORK_DIR/data"
  : >"$WORK_DIR/config.toml"
}

# 用当前 $WORK_DIR 运行 dirscope。
# 用法: ds <参数...>
ds() {
  "$BIN" --config "$WORK_DIR/config.toml" --data-dir "$WORK_DIR/data" "$@"
}

# 运行一条命令，标准输出写到文件，打印一行 "<标签> real=<秒> maxrss=<MiB>"，
# 并把真实时间（秒）存进 $MEASURED 供调用方汇总。
# macOS 自带的 time 用 -l，Linux 的 GNU time 用 -v。
# 用法: bench_measure <标签> <输出文件> <命令...>
bench_measure() {
  local label=$1 out=$2
  shift 2
  local err flag=-l
  err=$(mktemp) || return 1
  "$TIME" --version >/dev/null 2>&1 && flag=-v
  if ! "$TIME" $flag "$@" >"$out" 2>"$err"; then
    echo "$label: command failed"
    cat "$err"
    rm -f "$err"
    return 1
  fi
  local real rss
  if [ "$flag" = -l ]; then
    real=$(awk '$2 == "real" {print $1; exit}' "$err")
    rss=$(awk '$3 == "resident" {print $1; exit}' "$err")
  else
    rss=$(awk '$1 == "Maximum" && $2 == "resident" {print $NF * 1024; exit}' "$err")
    real=$(awk '$1 ~ /:$|:[0-9]/ && $NF ~ /^[0-9]+:[0-9.]+$/ {split($NF, t, ":"); print t[1] * 60 + t[2]; exit}' "$err")
  fi
  MEASURED=$real
  echo "$label real=${real}s maxrss=$((${rss:-0} / 1048576))MiB"
  rm -f "$err"
}

# 取一组数的中位数，输入用空格分隔。
# 用法: bench_median "<数...>"
bench_median() {
  printf '%s\n' $1 | sort -g | awk '{a[NR] = $1} END {print a[int((NR + 1) / 2)]}'
}
