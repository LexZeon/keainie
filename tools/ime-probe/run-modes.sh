#!/bin/bash
# SPDX-License-Identifier: MIT
# 在 Wine 里把输入法探针的几种做法各跑一遍，记下候选窗口和光标在哪（B95，docs/research/ime.md）。
#
# 用法：[IME_KEYS="…"] tools/ime-probe/run-modes.sh <环境> <结果文件夹> <做法…>
#   例：tools/ime-probe/run-modes.sh imeprobe /tmp/ime edit comp custom cand caret plain off
# 先跑 tools/ime-probe/build.sh 和 cargo build --release。
#
# 测试窗口要在前台、会自动打字、会把整台机器的输入法临时切到简体拼音（ime-keys 退出时切回），所以：
# - 等电脑 1 分钟没人动、屏幕没锁才开始，最多等 25 分钟；
# - 每种做法开始前，看上一种做完以后有没有人动过电脑，有就停。ime-keys 自己送的键可能也算「有人动」，
#   所以不看空闲多久，看上一种做完以后空闲是不是一直在涨。
# keainie run 等程序结束才返回，程序的输出写进日志（它的第一行告诉日志在哪）。
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
if [ $# -lt 3 ] || [ -z "$2" ]; then echo "用法：$0 <环境> <结果文件夹> <做法…>"; exit 2; fi
env=$1; out=$2; shift 2
# 送哪些键：默认打一次「nihao」、看候选窗口、空格上屏；IME_KEYS 可以换（比如连打两次组字）
keys=${IME_KEYS:-":pinyin nihao :wait :show :space :wait"}
mkdir -p "$out"
# 多少秒没人动；读不到就当刚有人动过（答 0），宁可不跑也不在有人用的时候送键
idle() { ioreg -c IOHIDSystem -d4 | awk '/HIDIdleTime/ {print int($NF / 1000000000); found = 1; exit} END {if (!found) print 0}'; }
locked() { ioreg -n Root -d1 | grep -q CGSSessionScreenIsLocked; }

waited=0
until ! locked && [ "$(idle)" -ge 60 ]; do
    if [ "$waited" -ge 1500 ]; then echo "等了 25 分钟，电脑一直有人用或者锁着，没跑"; exit 3; fi
    sleep 10; waited=$((waited + 10))
done
echo "开始：$(date +%H:%M:%S)，$(idle) 秒没人动"

end=0
for m in "$@"; do
    if locked; then echo "${m}：屏幕锁着，停"; break; fi
    if [ "$end" -gt 0 ] && [ "$(idle)" -lt $(( $(date +%s) - end - 2 )) ]; then
        echo "${m}：上一种做完以后有人动过电脑，停"; break
    fi
    # --events：启动后多打一行 JSON（launched 事件，log 字段是日志路径），不按给人看的那句话取，换了语言也取得到（Codex T-275）
    "$root/target/release/keainie" run --events "$env" "$root/target/ime-probe/ime-probe-x86_64.exe" "$m" 25 > "$out/$m.out" 2> "$out/$m.err" &
    run=$!
    log=
    for _ in $(seq 60); do
        log=$(sed -n 's/^{.*"event":"launched".*"log":"\([^"]*\)".*}$/\1/p' "$out/$m.out" 2>/dev/null | head -1)
        [ -n "$log" ] && break; sleep 0.5
    done
    if [ -z "$log" ]; then echo "${m}：30 秒没等到日志，停"; wait $run; break; fi
    for _ in $(seq 120); do grep -aq "^ready" "$log" 2>/dev/null && break; sleep 0.5; done
    # 探针进程的命令行以 exe 的 Mac 路径开头（Wine 换过 argv[0]）
    pid=$(pgrep -f "^$root/target/ime-probe/ime-probe-x86_64.exe $m" | head -1)
    sleep 1
    if [ -n "$pid" ]; then
        # shellcheck disable=SC2086 # 键一个一个分开传
        "$root/target/ime-probe/ime-keys" "$pid" $keys > "$out/$m.keys" 2>&1
    else
        echo "找不到探针进程" > "$out/$m.keys"
    fi
    wait $run
    cp "$log" "$out/$m.log" 2>/dev/null
    echo "${m}：$(grep -ahE '^ready|^text=|^chars=|^caret=' "$out/$m.log" | tr '\n' ' ')| $(grep -h '^candidate\|^stop' "$out/$m.keys" | tr '\n' ' ')"
    end=$(date +%s)
    sleep 2
done
echo "跑完：$(date +%H:%M:%S)"
