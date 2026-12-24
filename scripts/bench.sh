#!/bin/bash
# 硬件测试报告（MIT）：在这台 Mac 上跑冒烟测试和图形数字，写一份 Markdown 报告，不含用户名、路径、机器名这类隐私。
# 有 M3 以后芯片的人跑一下，把报告贴进 GitHub 的「硬件测试报告」issue（.github/ISSUE_TEMPLATE/hardware-report.yml），
# 不同芯片的结果就能放在一起比（docs/m3-plus.md）。
#
# 用法：scripts/bench.sh <keainie 可执行文件> [报告文件=bench-report.md] [--quick]
#       scripts/bench.sh --self-test     只检查去隐私（CI 里跑）
# 前提：探针和 bgfx-bench 已经编好（tools/<名字>/build.sh，要 mingw-w64）；没编的跳过，报告里写明。
# 会新建临时环境 bench-<进程号>，跑完移到废纸篓。图形探针会弹出几秒窗口。
# --quick 不跑 bgfx-bench（完整的大约多 5 分钟）。
set -u

# ---------- 去隐私 ----------
# 家目录换成 ~，用户名、电脑名、主机名换成 <隐藏>。太短（不到 3 个字符）的名字换了会弄坏正文，不按名字换，最后的检查也不按名字查；
# 但不管名字多长，Users 后面那一段（/Users/x、Z:\Users\x、\\?\unix\Users\x 这类 Mac、Windows 写法）都换掉、都查（顾问审查 7cf7828）。
# 电脑名、主机名只由苹果的通用名字组成的（Mac、MacBook-Pro-2、Mac mini (3)）认不出是谁，不当隐私：重启后网络没给名字时
# hostname -s 会变成 Mac，照换的话正文里每个 mac 都没了（和 keainie diagnose 的 generic_host 一样）。
generic_host() {
    perl -e '
        my @w = map { lc } grep { length } split /[-_ ()]+/, $ARGV[0];
        my $model = qr/^(mac|imac|macbook|air|pro|mini|studio)$/;
        exit((grep({ /mac/ && /$model/ } @w) && !grep({ !/$model/ && !/^\d+$/ } @w)) ? 0 : 1)' "$1"
}
private_values() {
    local h
    {
        printf '%s\n' "${USER:-$(id -un)}" "$(id -F 2>/dev/null)"
        for h in "$(scutil --get ComputerName 2>/dev/null)" "$(scutil --get LocalHostName 2>/dev/null)" "$(hostname -s 2>/dev/null)"; do
            generic_host "$h" || printf '%s\n' "$h"
        done
    } | awk 'length($0) >= 3' | sort -u
}
scrub() {
    PRIV="$(private_values)" HOMEDIR="$HOME" perl -pe '
        BEGIN { @p = sort { length($b) <=> length($a) } grep { length } split /\n/, $ENV{PRIV}; $h = $ENV{HOMEDIR} }
        s/\Q$h\E/~/g if length $h > 1;
        s{([/\\])Users([/\\])[^/\\\s"\x27]+}{$1Users$2<隐藏>}gi;
        for my $p (@p) { s/\Q$p\E/<隐藏>/gi }'
}
# 还有隐私就返回 1（不分大小写）
leaks() {
    local f=$1 v
    if [ "${#HOME}" -gt 1 ] && grep -qF "$HOME" "$f"; then
        echo "报告里还有家目录路径" >&2
        return 1
    fi
    if ! perl -ne 'while (m{[/\\]Users[/\\]([^/\\\s"\x27]+)}gi) { exit 1 if $1 ne "<隐藏>" }' "$f"; then
        echo "报告里还有 Users 下面的用户文件夹名" >&2
        return 1
    fi
    while IFS= read -r v; do
        [ -n "$v" ] || continue
        if grep -qiF -- "$v" "$f"; then
            echo "报告里还有用户名或电脑名" >&2
            return 1
        fi
    done < <(private_values)
    return 0
}

if [ "${1:-}" = "--self-test" ]; then
    tmp=$(mktemp -d) || exit 1
    trap 'rm -rf "${tmp:?}"' EXIT
    user=${USER:-$(id -un)}
    {
        echo "log: $HOME/.keainie/logs/x.log"
        echo "user=$user host=$(hostname -s) name=$(scutil --get ComputerName 2>/dev/null)"
        echo "upper=$(printf '%s' "$user" | tr '[:lower:]' '[:upper:]')"
        echo "chip=Apple M2 Max fps=59.9"
        # 用户名很短（不按名字换）时，Wine 日志里 Windows 写法的路径也要去掉（顾问审查 7cf7828）
        echo 'win: Z:\Users\al\AppData\x.log unix: \\?\unix\Users\al\x mac: /Users/al/x "/Users/bo"'
    } > "$tmp/in"
    scrub < "$tmp/in" > "$tmp/out"
    ok=1
    for h in Mac MacBook-Pro-2 "Mac mini (3)"; do generic_host "$h" || { echo "通用的主机名 $h 被当成了隐私" >&2; ok=0; }; done
    for h in Alices-MacBook-Pro Studio "Bob's Mac"; do generic_host "$h" && { echo "带人名的主机名 $h 没当隐私" >&2; ok=0; }; done
    leaks "$tmp/out" || ok=0
    grep -q "chip=Apple M2 Max fps=59.9" "$tmp/out" || { echo "正文被改坏了" >&2; ok=0; }
    grep -q "log: ~/.keainie/logs/x.log" "$tmp/out" || { echo "家目录没换成 ~" >&2; ok=0; }
    grep -qF 'win: Z:\Users\<隐藏>\AppData\x.log unix: \\?\unix\Users\<隐藏>\x mac: /Users/<隐藏>/x "/Users/<隐藏>"' "$tmp/out" ||
        { echo "Windows、Unix 写法的用户路径没去掉" >&2; ok=0; }
    # 检查本身要能抓到：没去隐私的原文必须被认出来
    if leaks "$tmp/in" 2>/dev/null; then
        echo "检查没认出原文里的家目录或用户路径" >&2
        ok=0
    fi
    grep -v '^log: \|^user=\|^upper=' "$tmp/in" > "$tmp/win-only"
    if leaks "$tmp/win-only" 2>/dev/null; then
        echo "检查没认出 Windows 写法的短用户名路径" >&2
        ok=0
    fi
    [ "$ok" -eq 1 ] && echo "RESULT ok" || echo "RESULT bad"
    [ "$ok" -eq 1 ]
    exit
fi

# ---------- 跑测试 ----------
k=${1:?keainie 可执行文件}
report=${2:-bench-report.md}
quick=0
for a in "$@"; do [ "$a" = "--quick" ] && quick=1; done
[ "$report" = "--quick" ] && report=bench-report.md
root=$(cd "$(dirname "$0")/.." && pwd)
t="$root/target"
env_name="bench-$$"
raw=$(mktemp -d) || exit 1
cleanup() {
    "$k" env delete "$env_name" --json >/dev/null 2>&1 || true
    rm -rf "${raw:?}"
}
trap cleanup EXIT
with_timeout() { perl -e 'alarm shift; exec @ARGV' "$@"; }
say() { echo "== $(date '+%H:%M:%S') $*" >&2; }

say "运行时、组件和自检"
SMOKE_TIMEOUT=120 "$root/scripts/smoke.sh" "$k" "$env_name" setup > "$raw/setup.txt" 2>&1
"$k" doctor --json > "$raw/doctor.json" 2>/dev/null
say "新环境 ${env_name}"
"$root/scripts/smoke.sh" "$k" "$env_name" env > "$raw/env.txt" 2>&1 || { scrub < "$raw/env.txt" >&2; exit 1; }
say "必过的探针"
SMOKE_TIMEOUT=120 "$root/scripts/smoke.sh" "$k" "$env_name" required > "$raw/required.txt" 2>&1
say "图形探针"
SMOKE_TIMEOUT=60 "$root/scripts/smoke.sh" "$k" "$env_name" gpu > "$raw/gpu.txt" 2>&1

# bgfx-bench：离屏，每项 3 次。D3D11、Vulkan 用环境默认的图形后端（auto，能用 DXMT 就用），D3D12 要 wined3d（B48）
: > "$raw/bgfx.tsv"
bgfx() {
    local graphics=$1 api=$2 n=$3 out log fps
    for _ in 1 2 3; do
        out=$(with_timeout 90 "$k" run "$env_name" "$t/bgfx-bench/bgfx-bench-x86_64.exe" "$api" offscreen 5 "$n" 2>&1)
        log=$(printf '%s\n' "$out" | grep -o '/[^ ]*\.log' | head -1)
        fps=$([ -n "$log" ] && grep -aoE '^fps=[0-9.]+|[ ]fps=[0-9.]+' "$log" | tail -1 | tr -dc '0-9.')
        printf '%s\t%s\t%s\t%s\n' "$graphics" "$api" "$n" "${fps:--}" >> "$raw/bgfx.tsv"
    done
}
if [ "$quick" -eq 0 ] && [ -f "$t/bgfx-bench/bgfx-bench-x86_64.exe" ]; then
    say "bgfx-bench（离屏，每项 3 次）"
    for api in d3d11 vulkan; do for n in 10 40 80; do bgfx auto "$api" "$n"; done; done
    "$k" env set "$env_name" --graphics wined3d >/dev/null 2>&1
    for n in 10 40 80; do bgfx wined3d d3d12 "$n"; done
fi

# ---------- 写报告 ----------
probe_lines() { grep -E '^(ok|bad) ' "$1" | sed -E 's/ +/ /g; s/^/    /'; }
{
    echo "# Keainie 硬件测试报告"
    echo
    echo "- 日期：$(date '+%Y-%m-%d')"
    echo "- Keainie：$("$k" --version 2>/dev/null)，提交 $(git -C "$root" rev-parse --short HEAD 2>/dev/null || echo '?')"
    echo
    echo "## 机器"
    echo
    python3 -I - "$raw/doctor.json" <<'PYEOF'
import json, sys
d = json.load(open(sys.argv[1]))
h = d.get("host", {}); g = h.get("gpu") or {}
gib = lambda b: f"{b / 2**30:.0f} GB" if b else "?"
rows = [
    ("芯片", h.get("chip")),
    ("CPU", f'{h.get("performance_cores", "?")} 性能核 + {h.get("efficiency_cores", "?")} 效率核（逻辑 {h.get("logical_cpus", "?")}）'),
    ("内存", gib(h.get("memory_bytes"))),
    ("GPU", f'{g.get("model", "?")}，{g.get("cores", "?")} 核，Metal {g.get("metal", "?")}，驱动代号 {g.get("generation", "?")}'),
    ("macOS", f'{h.get("macos_version", "?")}（{h.get("macos_build", "?")}）'),
    ("Rosetta", "有" if h.get("rosetta") else "没有"),
]
print("| 项目 | 值 |\n|---|---|")
for k, v in rows:
    print(f"| {k} | {v} |")
print()
print("自检：" + "、".join(("✓ " if c.get("ok") else "✗ ") + c.get("id", "?") for c in d.get("checks", [])))
PYEOF
    echo
    echo "## 冒烟测试"
    echo
    echo "必过的探针（$(tail -1 "$raw/required.txt")）："
    echo
    probe_lines "$raw/required.txt"
    echo
    echo "图形探针（$(tail -1 "$raw/gpu.txt")）："
    echo
    probe_lines "$raw/gpu.txt"
    echo
    echo "## bgfx-bench（离屏 1280x720，每次 5 秒，N×N 个立方体，每项 3 次）"
    echo
    if [ -s "$raw/bgfx.tsv" ]; then
        python3 -I - "$raw/bgfx.tsv" <<'PYEOF'
import sys, statistics
runs = {}
for line in open(sys.argv[1]):
    g, api, n, fps = line.rstrip("\n").split("\t")
    runs.setdefault((g, api, int(n)), []).append(fps)
print("| 图形后端 | API | N | 3 次的帧率 | 中位数 |\n|---|---|---|---|---|")
for (g, api, n), v in runs.items():
    nums = [float(x) for x in v if x not in ("", "-")]
    med = f"{statistics.median(nums):.1f}" if nums else "失败"
    print(f"| {g} | {api} | {n} | {' / '.join(v)} | {med} |")
PYEOF
    elif [ "$quick" -eq 1 ]; then
        echo "（--quick，没跑）"
    else
        echo "（没有 target/bgfx-bench/bgfx-bench-x86_64.exe：先运行 tools/bgfx-bench/build.sh）"
    fi
} | scrub > "$raw/report.md"

if ! leaks "$raw/report.md"; then
    echo "报告里还有隐私，没有写出（这是 bench.sh 的问题，请报告给我们）" >&2
    exit 1
fi
cp "$raw/report.md" "$report"
say "报告：${report}（贴进 GitHub 的「硬件测试报告」issue 前请再看一遍）"
grep -q "RESULT ok" "$raw/required.txt"
