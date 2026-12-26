#!/bin/bash
# SPDX-License-Identifier: MIT
# 底座一轮的检查，一条命令（ADR 0252）：先并行编（release、两种架构的测试和 clippy），再并行跑
# 整卷、窗口题、三角形、小游戏、Mac 真输入、管道、小题、真程序、两种架构的测试，最后打一页记分牌，和上一轮逐题比。
#
# 用法：tools/base-round/round.sh <这一轮的工作文件夹> [上一轮的工作文件夹]
#   KEAINIE_BASE_RT     运行时副本（必须，里面有 lib/wine/x86_64-windows/ntdll.dll）
#   KEAINIE_BASE_KEEP   棘轮的底（answers.sh ratchet 用的 .keep.tsv，没有就不比棘轮）
#   KEAINIE_BASE_REAL   真程序文件夹（默认 ~/.keainie/base/drive_c/real-programs）
#   CARGO_TARGET_DIR    x86_64 的编译目录（默认 <工作文件夹>/target）；arm64 用仓库默认的
#   ROUND_SKIP          不跑的几样，空格分开：whole whole32 window console triangle rotation d3d12 game macinput clipmac drives pipes small real apps tests clippy
#   KEAINIE_BASE_DXMT   三角形、小游戏、转向题用的 DXMT 根目录（默认装好的 k3，带补丁 0003，转向全对，ADR 0295；k1 只对 87 道）
#   ROUND_MAIN_SCREEN   开窗口的几样也在主屏上跑（默认接着副屏时摆到副屏上，ADR 0295）
#   ROUND_TIME          跑完以后和上一轮的程序交替成对量快慢：名字,名字[:轮数]（量的时候别的都停了，不互相挤）
#   ROUND_SOFT          三个大软件放在哪（里面 code/app、vlc/app/vlc-*、fx/app/core、v/测试视频.mp4）：别的都跑完以后跑 M9 的三份验收。不给就不跑
#   KEAINIE_BASE_PERF   真游戏的文件夹（有 perf.args，tools/base-perf/game-cost.sh）：别的都跑完以后量三遍一帧花多少，
#                       记分牌加「性能」一行，按每帧指令和上一轮的 perf.txt 比（ADR 0297、0298）。不给就不量
#
# 每样的输出在工作文件夹里（whole.tsv、window.out、real.tsv、tests-arm.txt……），记分牌也存一份 score.txt。
set -u
# bash 边读边执行：跑着的时候改了这个文件，后面会读错（ADR 0255 那一轮踩到）。先复制一份到工作文件夹再跑那一份
if [ -z "${ROUND_COPY:-}" ]; then
    mkdir -p "${1:?用法：round.sh <工作文件夹> [上一轮的工作文件夹]}"
    cp "$0" "$1/round.sh"
    ROUND_COPY=$(cd "$(dirname "$0")" && pwd) exec bash "$1/round.sh" "$@"
fi
here=$ROUND_COPY
repo=$(cd "$here/../.." && pwd)
W=${1:?用法：round.sh <工作文件夹> [上一轮的工作文件夹]}
P=${2:-}
RT=${KEAINIE_BASE_RT:?要 KEAINIE_BASE_RT（运行时副本）}
N="$RT/lib/wine/x86_64-windows/ntdll.dll"
REAL=${KEAINIE_BASE_REAL:-$HOME/.keainie/base/drive_c/real-programs}
SKIP=" ${ROUND_SKIP:-} "
mkdir -p "$W/bin" "$W/exe"
# 先排好版：静态检查里查 cargo fmt，ADR 0257、0258 两轮都是跑完一整轮才发现没排（ADR 0258 那一轮的流程改进）
(cd "$repo/base" && cargo fmt --all) || echo "base 的 cargo fmt 没跑成" >&2
W=$(cd "$W" && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$W/target}
B="$W/bin/keainie-base"
skip() { [[ "$SKIP" == *" $1 "* ]]; }
# 开真窗口的三样（三角形、小游戏、Mac 输入）接着副屏时摆到副屏上跑，不占主屏（KEAINIE_BASE_SHOW_ON，ADR 0295）：
# 程序看到的只有那一块屏，答案不变；没接副屏时什么都不挪。ROUND_MAIN_SCREEN=1 照旧在主屏上跑
SHOW_ON=1
[ -n "${ROUND_MAIN_SCREEN:-}" ] && SHOW_ON=
# 开了会抢前台：没人在用电脑时才开，最多等 ROUND_WAIT 秒（缺省 600），等不到就这几样没跑、记分牌上说一声
seen() { IDLE_WAIT=${ROUND_WAIT:-600} KEAINIE_BASE_SHOW_ON="$SHOW_ON" "$repo/tools/milestones/idle.sh" "$@"; }

# 真 Windows 的答案是英语的机器给的：底座的界面语言跟着 Mac 走，分数不能跟着变（KEAINIE_BASE_LANG，见 host/src/nls.rs）
export KEAINIE_BASE_LANG=${KEAINIE_BASE_LANG:-en-US}
started=$(date +%s)

# ---- 第一段：编 ----
build_bench() { # 和 tools/base-bench/timing.py 的 compile_bench 一样编；输出只给 $1
    x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Wno-cast-function-type -o "$1" "$repo/tools/base-bench/bench.c" -ladvapi32
}
build_exe() { # 源码比 exe 新才编
    local out=$1 src=$2; shift 2
    [ -f "$W/exe/$out" ] && [ "$W/exe/$out" -nt "$src" ] && return 0
    "$@" "$W/exe/$out" > "$W/exe/$out.log" 2>&1
}
(
    cd "$repo/base" && cargo build -q --release --target x86_64-apple-darwin -p base-host > "$W/build.txt" 2>&1 &&
        cp "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/keainie-base" \
            "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/libbase_host.dylib" "$W/bin/"
) &
(
    t="$repo/tools/nt-answers"
    newest=$(ls -t "$t"/probe.c "$t"/q_*.h | head -1)
    build_exe probe.exe "$newest" "$t/answers.sh" build
    build_exe probe32.exe "$newest" env CC=i686-w64-mingw32-gcc "$t/answers.sh" build
    build_exe window.exe "$t/window.c" "$t/answers.sh" build-window
    build_exe console.exe "$t/console.c" "$t/answers.sh" build-console
    build_exe bench.exe "$repo/tools/base-bench/bench.c" build_bench
) &
if ! skip tests; then
    # arm 那份带上记账开关编（ADR 0297），x86 那份不带：两种都编到
    (cd "$repo/base" && cargo test -q -p base-host -p base-nt --features base-host/count --no-run > /dev/null 2>&1) &
    (cd "$repo/base" && cargo test -q -p base-host -p base-nt --no-run --target x86_64-apple-darwin > /dev/null 2>&1) &
fi
if ! skip clippy; then
    (cd "$repo/base" && cargo clippy -q -p base-host -p base-nt --all-targets --features base-host/count -- -D warnings > "$W/clippy-arm.txt" 2>&1; echo "退出 $?" >> "$W/clippy-arm.txt") &
    (cd "$repo/base" && cargo clippy -q -p base-host -p base-nt --all-targets --target x86_64-apple-darwin -- -D warnings > "$W/clippy-x86.txt" 2>&1; echo "退出 $?" >> "$W/clippy-x86.txt") &
fi
# check.sh 里几秒就能做完的静态检查也在这里先过一遍，免得提交时才被退回（ADR 0252 流程改进日志）
(
    cd "$repo" || exit 1
    bad=0
    perl -ne 'if (/\$[A-Za-z_]\w*[^\x00-\x7f]/) { print "$ARGV:$.: $_"; $bad = 1 } close ARGV if eof; END { exit($bad ? 1 : 0) }' \
        scripts/*.sh tools/*/*.sh .github/workflows/*.yml || bad=1
    if command -v shellcheck > /dev/null; then
        shs=()
        for f in scripts/*.sh tools/*/*.sh; do grep -q zsh < <(head -1 "$f") || shs+=("$f"); done
        shellcheck -S warning "${shs[@]}" || bad=1
    fi
    if command -v actionlint > /dev/null; then actionlint || bad=1; fi
    tools/nt-answers/answers.sh --self-test > /dev/null 2>&1 || { echo "answers.sh 自测没过"; bad=1; }
    (cd base && cargo fmt --all --check > /dev/null 2>&1) || { echo "base 没 cargo fmt"; bad=1; }
    # 底座依赖的 Mac 行为还在不在（ADR 0255）：苹果改了，靠它的缓存、核对要重新看
    facts="$W/mac-facts"
    mkdir -p "$facts.d" && cc -O1 -o "$facts" tools/base-round/mac-facts.c && "$facts" "$facts.d" || { echo "Mac 的行为变了，见上"; bad=1; }
    echo "退出 $bad"
) > "$W/static.txt" 2>&1
wait
if [ ! -x "$B" ]; then
    echo "release 没编过：" && tail -20 "$W/build.txt"
    exit 1
fi
built=$(date +%s)

# ---- 第二段：跑 ----
if ! skip whole; then
    (
        cd "$W/exe" || exit 1
        KEAINIE_BASE_VERBOSE=1 timeout 300 "$B" --ntdll-start "$N" "$W/exe/probe.exe" > "$W/whole.raw" 2> "$W/whole.err"
        tr -d '\r' < "$W/whole.raw" > "$W/whole.tsv"
        LC_ALL=C awk -f "$repo/tools/nt-answers/compare.awk" "$W/whole.tsv" "$repo"/tools/nt-answers/windows/*.tsv > "$W/whole.score"
        if [ -n "${KEAINIE_BASE_KEEP:-}" ]; then
            bash "$repo/tools/nt-answers/answers.sh" ratchet "$W/whole.tsv" "$KEAINIE_BASE_KEEP" > "$W/ratchet.txt" 2>&1
            echo "退出 $?" >> "$W/ratchet.txt"
        fi
    ) &
fi
if ! skip whole32; then
    # 32 位程序的整卷：题会在当前文件夹里建文件，和 64 位那份同时跑，各用各的文件夹
    (
        mkdir -p "$W/run32" && cd "$W/run32" || exit 1
        KEAINIE_HOME="$W/home-32" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_VERBOSE=1 timeout 300 "$B" --ntdll-start "$N" "$W/exe/probe32.exe" 2> "$W/whole32.err" | tr -d '\r' > "$W/whole32.tsv"
        LC_ALL=C awk -f "$repo/tools/nt-answers/compare.awk" "$W/whole32.tsv" "$repo"/tools/nt-answers/windows32/*.tsv > "$W/whole32.score"
    ) &
fi
if ! skip window; then
    # 不开 Mac 窗口（KEAINIE_BASE_HEADLESS，ADR 0275）：几十扇题里的窗口不往屏幕上弹、不抢前台；Mac 那一半由 macinput 题管
    # 只当有主显示器一台（KEAINIE_BASE_ONE_DISPLAY，ADR 0291）：和出答案的真 Windows 一样，分数不跟着接没接副屏变
    # 整卷分三份同时跑（window.c 的 first、rest、last），答案接在一起；各用各的环境文件夹，不然几份的窗口会互相抢前台
    (
        for half in first rest last; do
            (cd "$W/exe" && KEAINIE_HOME="$W/home-$half" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 timeout 260 "$B" --ntdll-start "$N" "$W/exe/window.exe" "$half" 2> "$W/window-$half.err" | tr -d '\r' > "$W/window-$half.out"
                echo "${PIPESTATUS[0]}" > "$W/window-$half.code") &
        done
        wait
        "$repo/tools/nt-answers/halves.sh" "$W/window" > "$W/window.out" 2> "$W/window.short" # 哪一份没跑完，记分牌要说
        cat "$W/window-first.err" "$W/window-rest.err" "$W/window-last.err" > "$W/window.err"
    ) &
fi
# 控制台（里程碑 M1）：在伪终端里跑（`man script`），Mac 的终端就是控制台；标准输入接 /dev/null，script 才开得了伪终端
if ! skip console; then
    (cd "$W/exe" && script -q /dev/null timeout 60 "$B" --ntdll-start "$N" "$W/exe/console.exe" "$W/console.raw" < /dev/null > /dev/null 2>&1
        tr -d '\r' < "$W/console.raw" > "$W/console.out" 2> /dev/null) &
fi
if ! skip triangle; then
    (seen "$repo/tools/nt-answers/triangle.sh" "$B" "$N" "$W/triangle" > "$W/triangle.txt" 2>&1) &
fi
# 交换链转向（ADR 0295）；三角形、小游戏、转向都用 KEAINIE_BASE_DXMT 给的 DXMT，不给用装好的 k3（2026-12-19 发布，带补丁 0003）
if ! skip rotation; then
    (seen "$repo/tools/nt-answers/rotation.sh" "$B" "$N" "$W/rotation" > "$W/rotation.txt" 2>&1) &
fi
# 我们自己写的 D3D12 → Metal（base/d3d12，里程碑 M7b）：现编，在底座上跑 D3D12 探针，和真 Windows 的答案比
if ! skip d3d12; then
    ("$repo/tools/d3d12-probe/ours.sh" "$B" "$N" "$W/d3d12" > "$W/d3d12.txt" 2>&1) &
fi
if ! skip game; then
    (seen "$repo/tools/nt-answers/game.sh" "$B" "$N" "$W/game" > "$W/game.txt" 2>&1) &
fi
if ! skip macinput; then
    (seen "$repo/tools/nt-answers/macinput.sh" "$B" "$N" "$W/macinput" > "$W/macinput.txt" 2>&1) &
fi
# Mac 的程序读 Windows 程序放的剪贴板：不开窗口，剪贴板用自己的一块
if ! skip clipmac; then
    ("$repo/tools/nt-answers/clipmac.sh" "$B" "$N" "$W/clipmac" > "$W/clipmac.txt" 2>&1) &
fi
# 环境给的盘符，没给的 Mac 文件夹程序够不着；停一个环境（ADR 0320）：不开窗口，十来秒
if ! skip drives; then
    for one in drives leave; do
        ("$repo/tools/nt-answers/$one.sh" "$B" "$N" "$W/$one" > "$W/$one.txt" 2>&1; echo "退出 $?" >> "$W/$one.txt") &
    done
fi
if ! skip pipes; then
    (
        R="$RT/lib/wine/x86_64-windows"
        win="Z:$(printf '%s' "$R" | tr / '\\')"
        good=0
        for _ in $(seq 20); do
            got=$(cd "$W" && timeout 30 "$B" --ntdll-start "$N" "$R/cmd.exe" /c "echo zz| $win\\sort.exe" 2> /dev/null | tr -d '\r')
            [ "$got" = "zz" ] && good=$((good + 1))
        done
        echo "$good / 20" > "$W/pipes.txt"
    ) &
fi
# 单独成一份的小题：两个进程之间的事、网络、命名对象这些（v5-96 起：等别的程序闲下来那一样退步了，整卷、窗口题都看不出来）
if ! skip small; then
    ("$repo/tools/nt-answers/small.sh" "$B" "$RT" "$W/small" > "$W/small.txt" 2>&1) &
    ("$repo/tools/nt-answers/firefox/check.sh" "$B" "$N" > "$W/firefox.txt" 2>&1; echo "退出 $?" >> "$W/firefox.txt") &
fi
if ! skip real && [ -d "$REAL" ]; then
    (
        bash "$repo/tools/real-programs/run.sh" "$REAL" "$B" --ntdll-start "$N" > "$W/real.tsv" 2> "$W/real.err"
        bash "$repo/tools/real-programs/score.sh" "$W/real.tsv" > "$W/real.txt" 2>&1
    ) &
fi
if ! skip tests; then
    (cd "$repo/base" && cargo test -q -p base-host -p base-nt --features base-host/count --no-fail-fast > "$W/tests-arm.txt" 2>&1; echo "退出 $?" >> "$W/tests-arm.txt") &
    (cd "$repo/base" && cargo test -q -p base-host -p base-nt --no-fail-fast --target x86_64-apple-darwin > "$W/tests-x86.txt" 2>&1; echo "退出 $?" >> "$W/tests-x86.txt"
        # 经运行时 ntdll.dll 自己的启动流程跑的那几道（through_a_patched_ntdll_*，ADR 0167、0266）：check.sh 给的是 k6 的 ntdll，
        # 它们没给 KEAINIE_BASE_PATCHED_NTDLL 就跳过、从来没自动跑过；这里拿这一轮的运行时跑
        KEAINIE_BASE_NTDLL=$N KEAINIE_BASE_PATCHED_NTDLL=$N cargo test -q -p base-host --target x86_64-apple-darwin --test run_exe \
            -- --ignored through_a_patched_ntdll > "$W/tests-patched.txt" 2>&1; echo "退出 $?" >> "$W/tests-patched.txt") &
fi
wait
# 三个大软件像人一样用一遍（v5-97 起）：画面和窗口分在两个进程的，整卷、窗口题都全绿时照样能是空的。
# 放在别的都跑完以后：机器忙时火狐开门就要半分钟。收尾按程序的路径停进程，所以各用一份底座
if ! skip apps && [ -n "${ROUND_SOFT:-}" ]; then
    for app in code vlc firefox; do
        mkdir -p "$W/apps/$app" "$W/apps/shots-$app" && cp "$W"/bin/* "$W/apps/$app/"
    done
    vlc=$(find "$ROUND_SOFT/vlc/app" -maxdepth 1 -name 'vlc-*' | head -1)
    m9() { # 哪一个 参数…
        local app=$1; shift
        timeout 280 bash "$repo/tools/milestones/M9-$app.sh" "$W/apps/$app/keainie-base" "$N" "$@" > "$W/apps/$app.txt" 2>&1
    }
    m9 code "$ROUND_SOFT/code/app" "$W/apps/shots-code" &
    m9 vlc "$vlc" "$ROUND_SOFT/v/测试视频.mp4" &
    m9 firefox "$ROUND_SOFT/fx/app/core" "$W/apps/shots-firefox" &
    wait
fi
ran=$(date +%s)

# ---- 记分牌 ----
{
    echo "== 底座这一轮（编 $((built - started)) 秒，跑 $((ran - built)) 秒）=="
    if [ -f "$W/whole.score" ]; then
        sed -n 's/^题\t/整卷  /p; s/^分数\t/按调用  /p' "$W/whole.score"
        grep "^没全对" "$W/whole.score" | cut -c1-200
    fi
    if [ -f "$W/whole32.score" ]; then
        sed -n 's/^题\t/32 位  /p' "$W/whole32.score"
    fi
    [ -f "$W/ratchet.txt" ] && echo "棘轮  $(tail -1 "$W/ratchet.txt")；不是新题的：$(grep -vc '新题，还没对\|^退出' "$W/ratchet.txt")"
    [ -f "$W/window.out" ] && echo "窗口  $(awk -f "$here/wscore.awk" "$W/window.out" "$repo"/tools/nt-answers/window/windows-{2022,2025}.tsv)$(sed 's/^/；/' "$W/window.short" 2> /dev/null | tr -d '\n')"
    # 窗口题里底座说「还没做」的（ADR 0275：没做的悄悄答 0，旧题可能碰巧对，IsWindow 就是这样藏了很久）
    if [ -f "$W/window.err" ]; then
        grep -h '^底座还没做\|^底座不认识' "$W/window.err" | sort -u > "$W/window.todo"
        echo "窗口题里还没做的  $(wc -l < "$W/window.todo" | tr -d ' ') 种（全文在 window.todo）：$(sed 's/^底座还没做这个系统调用：//; s/^底座还没做//; s/^底座//; s/（0x[0-9a-f]*）$//' "$W/window.todo" | tr '\n' ' ' | cut -c1-400)"
    fi
    [ -f "$W/console.out" ] && echo "控制台  $(awk -f "$here/wscore.awk" "$W/console.out" "$repo"/tools/nt-answers/console/windows-{2022,2025}.tsv)"
    [ -f "$W/triangle.txt" ] && echo "三角形  $(tail -1 "$W/triangle.txt")"
    [ -f "$W/rotation.txt" ] && grep -m1 "^转向" "$W/rotation.txt"
    [ -f "$W/d3d12.txt" ] && echo "自己的 D3D12  $(grep -m1 '^D3D12 ' "$W/d3d12.txt") $(grep -c '没做' "$W/d3d12.txt" | sed 's/^0$//; s/^\([0-9][0-9]*\)$/（撞上没做的 \1 处）/')"
    [ -f "$W/game.txt" ] && echo "小游戏  $(grep -m1 '^小游戏' "$W/game.txt")"
    [ -f "$W/macinput.txt" ] && echo "Mac 输入  $(grep -m1 '^Mac 输入' "$W/macinput.txt")"
    for one in triangle rotation game macinput; do # 有人在用电脑，没开成的
        [ -f "$W/$one.txt" ] && grep -m1 '^一直有人在用电脑\|^有人来用电脑了' "$W/$one.txt"
    done
    [ -f "$W/clipmac.txt" ] && grep -m1 '^Mac 读剪贴板' "$W/clipmac.txt"
    for one in drives leave; do
        [ -f "$W/$one.txt" ] && echo "环境的盘符、停环境（$one.sh）  对 $(grep -c '^对' "$W/$one.txt")，不对 $(grep -c '^不对' "$W/$one.txt")，$(tail -1 "$W/$one.txt")"
    done
    [ -f "$W/pipes.txt" ] && echo "管道  $(cat "$W/pipes.txt")"
    [ -f "$W/small.txt" ] && grep '^小题' "$W/small.txt"
    [ -f "$W/firefox.txt" ] && echo "火狐要的题  $(grep -c '行都一样' "$W/firefox.txt") 份一样，$(tail -1 "$W/firefox.txt")"
    for app in code vlc firefox; do
        [ -f "$W/apps/$app.txt" ] && grep -E '^(VS Code|VLC|火狐) [0-9]+ / |没过 ' "$W/apps/$app.txt"
    done
    [ -f "$W/real.txt" ] && echo "真程序  $(grep -m1 '真程序' "$W/real.txt") $(grep '不对' "$W/real.txt" | tr '\n' ' ')"
    [ -f "$W/static.txt" ] && echo "静态检查（check.sh 里快的那几样）  $(tail -1 "$W/static.txt")"
    for a in arm x86; do
        [ -f "$W/tests-$a.txt" ] && echo "测试 $a  $(grep -c 'test result: ok' "$W/tests-$a.txt") 组过，$(grep -c 'FAILED' "$W/tests-$a.txt") 处失败，$(tail -1 "$W/tests-$a.txt")"
        [ -f "$W/clippy-$a.txt" ] && echo "clippy $a  $(tail -1 "$W/clippy-$a.txt")"
    done
    [ -f "$W/tests-patched.txt" ] && echo "经运行时 ntdll 的测试  $(grep -o '[0-9]* passed; [0-9]* failed' "$W/tests-patched.txt" | tail -1)，$(tail -1 "$W/tests-patched.txt")"
    if [ -n "$P" ] && [ -f "$P/whole.tsv" ] && [ -f "$W/whole.tsv" ]; then
        echo "-- 和上一轮比（${P}）--"
        python3 -I "$here/diff.py" "$P/whole.tsv" "$W/whole.tsv" "$repo/tools/nt-answers/windows"
    fi
    if [ -n "$P" ] && [ -f "$P/whole32.tsv" ] && [ -f "$W/whole32.tsv" ]; then
        echo "32 位的整卷："
        python3 -I "$here/diff.py" "$P/whole32.tsv" "$W/whole32.tsv" "$repo/tools/nt-answers/windows32"
        # 窗口题也逐题比（ADR 0271）：显示器个数、屏幕大小这些跟着这台 Mac 此刻接的显示器变，多对、多错先看是不是它
        if [ -f "$P/window.out" ] && [ -f "$W/window.out" ]; then
            echo "窗口题："
            python3 -I "$here/diff.py" "$P/window.out" "$W/window.out" "$repo/tools/nt-answers/window"
        fi
    fi
} | tee "$W/score.txt"

# ---- 性能：真游戏一帧花多少（别的都跑完了才量，ADR 0297） ----
if [ -n "${KEAINIE_BASE_PERF:-}" ]; then
    (export KEAINIE_BASE_SHOW_ON="$SHOW_ON"; "$repo/tools/base-perf/game-cost.sh" "$B" "$N" "$KEAINIE_BASE_PERF" "$W/perf" 3) > "$W/perf.txt" 2>&1
    {
        grep -m1 '^性能' "$W/perf.txt" || echo "性能  没量成（$W/perf.txt）"
        # 按每帧指令比（ADR 0298）：同一份底座几遍差 0.3%，多 3% 以上算变慢；每帧 CPU 跟着落在能效核上的多少走（±16%），只看不比
        if [ -n "$P" ] && [ -f "$P/perf.txt" ]; then
            python3 -I - "$P/perf.txt" "$W/perf.txt" <<'PY'
import re, sys
def instr(path):
    m = re.search(r"每帧指令 ([0-9.]+) 百万条", open(path, encoding="utf-8").read())
    return float(m.group(1)) if m else None
def fps(path):
    m = re.search(r"([0-9.]+) 帧/秒", open(path, encoding="utf-8").read())
    return float(m.group(1)) if m else None
a, b = instr(sys.argv[1]), instr(sys.argv[2])
fa, fb = fps(sys.argv[1]), fps(sys.argv[2])
if a and b and fa and fb and abs(fb - fa) > fa * 0.05:
    # 帧率变了（窗口落到了别的刷新率的屏幕上、屏幕换了）：每帧的活跟着变（60 和 120 帧差 2.5%，ADR 0300 后来），不比
    print(f"性能和上一轮比  帧率不一样（{fa:.0f} → {fb:.0f} 帧/秒），每帧指令 {a:.2f} → {b:.2f} 百万条，不比；看屏幕再量")
elif a and b:
    change = (b - a) / a * 100
    print(f"性能和上一轮比  每帧指令 {a:.2f} → {b:.2f} 百万条（{change:+.1f}%）" + ("  变慢了，查一下" if change > 3 else ""))
PY
        fi
    } | tee -a "$W/score.txt"
fi

# ---- 要的话再量快慢（别的都跑完了才量） ----
if [ -n "${ROUND_TIME:-}" ] && [ -n "$P" ] && [ -x "$P/bin/keainie-base" ]; then
    names=${ROUND_TIME%%:*}
    rounds=16
    [[ "$ROUND_TIME" == *:* ]] && rounds=${ROUND_TIME##*:}
    (cd "$W/exe" && python3 -I "$here/pair.py" "$P/bin/keainie-base" "$B" "$N" "$W/exe/bench.exe" "$rounds" "$names") | tee -a "$W/score.txt"
fi
