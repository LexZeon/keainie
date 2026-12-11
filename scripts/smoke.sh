#!/bin/bash
# 冒烟测试：用默认运行时建一个新环境，跑一组探针，确认装好就能用（MIT）。本机和 CI（.github/workflows/smoke.yml）共用。
#
# 用法：scripts/smoke.sh <keainie 可执行文件> [环境名=smoke]
# 前提：探针已经编好（target/<探针>/，用 tools/<探针>/build.sh；要 mingw-w64）。
# 必过的探针失败时退出码为 1；图形探针（要 Metal）只报告，不算失败（GitHub 的 macOS 虚拟机没有 GPU）。
# 跑完把环境移到废纸篓（keainie env delete）。
# 每个探针最多等 SMOKE_TIMEOUT 秒（默认 300）。
set -u
k=${1:?keainie 可执行文件}
env_name=${2:-smoke}
root=$(cd "$(dirname "$0")/.." && pwd)
t="$root/target"
fail=0
probe_timeout=${SMOKE_TIMEOUT:-300}
stamp() { echo "== $(date '+%H:%M:%S') $*"; }

# 超时：macOS 没有 timeout 命令，用 perl 的 alarm（超时退出码 142）
with_timeout() { perl -e 'alarm shift; exec @ARGV' "$@"; }

# run_probe <必过 1/0> <期望退出码> <名字> <程序> [参数…]：成功要求退出码对得上，期望 0 时日志里还要有 RESULT ok
run_probe() {
    local required=$1 want=$2 name=$3
    shift 3
    local start end out code log status
    start=$(date +%s)
    out=$(with_timeout "$probe_timeout" "$k" run "$env_name" "$@" 2>&1)
    code=$?
    end=$(date +%s)
    log=$(printf '%s\n' "$out" | grep -o '/[^ ]*\.log' | head -1)
    status=ok
    if [ "$code" -ne "$want" ]; then
        status=bad
    elif [ "$want" -eq 0 ] && [ -n "$log" ] && ! grep -aq "RESULT ok\|smoke-ok" "$log"; then
        status=bad
    fi
    printf '%-4s %-28s 退出码 %-4s %3ss %s\n' "$status" "$name" "$code" "$((end - start))" \
        "$([ -n "$log" ] && grep -ahE 'RESULT|fps=' "$log" | tr -d '\r' | tr '\n' ' ' | cut -c1-90)"
    if [ "$status" = bad ]; then
        [ "$code" -eq 142 ] && echo "    （超时 ${probe_timeout} 秒）"
        [ -n "$out" ] && printf '%s\n' "$out" | tail -5 | sed 's/^/    > /'
        [ -n "$log" ] && tail -20 "$log" | tr -d '\r' | sed 's/^/    | /'
        [ "$required" -eq 1 ] && fail=1
    fi
    # 崩溃探针之类会留下后台进程，等环境安静下来再跑下一个，免得互相影响
    return 0
}

stamp "运行时和组件"
"$k" runtime install --json || fail=1
"$k" component install dxmt --json || fail=1
stamp "自检"
"$k" doctor --json | python3 -I -c 'import json,sys; d=json.load(sys.stdin); print("available", d["available"]); [print(("ok  " if c["ok"] else "bad ") + c["id"] + "：" + c.get("summary","")) for c in d["checks"]]' || true

stamp "新环境"
"$k" env delete "$env_name" --json >/dev/null 2>&1
start=$(date +%s)
if ! with_timeout 300 "$k" env create "$env_name"; then
    echo "env create 失败或超时，初始化日志最后 40 行："
    tail -40 "$HOME/.keainie/logs/$env_name-init.log" 2>/dev/null | tr -d '\r'
    exit 1
fi
echo "env create：$(( $(date +%s) - start )) 秒"

stamp "探针"
run_probe 1 0 "cmd /c echo" cmd /c echo smoke-ok
for a in x86_64 i686; do
    run_probe 1 0 "cpu-probe-$a" "$t/cpu-probe/cpu-probe-$a.exe"
done
for a in x86_64 i686; do
    run_probe 1 0 "mshtml-probe-$a" "$t/mshtml-probe/mshtml-probe-$a.exe"
done
run_probe 1 1 "crash-probe-i686（应退出码 1）" "$t/crash-probe/crash-probe-i686.exe"
for a in x86_64 i686; do
    run_probe 0 0 "d3d9-probe-${a}（要 GPU）" "$t/d3d9-probe/d3d9-probe-$a.exe"
    run_probe 0 0 "d3d11-probe-${a}（要 GPU）" "$t/d3d11-probe/d3d11-probe-$a.exe"
done

"$k" env delete "$env_name" --json >/dev/null 2>&1 || true
[ "$fail" -eq 0 ] && echo "RESULT ok" || echo "RESULT bad"
exit "$fail"
