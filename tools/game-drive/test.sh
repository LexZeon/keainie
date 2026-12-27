#!/bin/bash
# SPDX-License-Identifier: MIT
# 这一套的自测：真的 M7b.sh、play.sh、drive.sh、ab.sh、queue.sh、guard.sh、memory.sh、stall.py，配假的游戏、Steam、keainie、桌面、键鼠，
# 把「半路出事」的那些路走一遍：崩了、被叫停、整组收到信号、机器死了重来、内存和磁盘不够。不开窗口、不发键鼠、不用显卡，不碰真的环境。
#   tools/game-drive/test.sh [只跑哪几样…]     全跑约一分钟（一起跑的）；样子有哪些见下面的 case_ 开头的函数
# 只有 act 是真的编出来试一下「终端关掉时松不松手」：动作排在一分钟以后，什么都不会发出去。
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
# 建不出来就停：bash 3.2 的 cd "" 算成功、留在原地，接着往下走 work 就成了当前文件夹，末尾整个删掉
work=$(mktemp -d "${TMPDIR:-/tmp}/game-drive-test.XXXXXX") || exit 1
work=$(cd "$work" && pwd -P) || exit 1

# ---- 每一样自己一个盒子：一份脚本、一套假的 ----
box() { # <名>
    name=$1
    export FAKE=$work/$name
    id=$name-$$ # 编号放后面：「died」的样子不许认到「died_changed」的
    game="kgdgam[e]-$id" steam="kgdstea[m]-$id"
    tree=$FAKE/tree drive=$FAKE/tree/tools/game-drive round=$FAKE/round
    mkdir -p "$tree/tools/milestones" "$tree/target/gpu-health" "$FAKE/bin" "$FAKE/tools" "$FAKE/home"
    cp -R "$root/tools/game-drive" "$root/tools/gpu-health" "$tree/tools/"
    # 真的样子认得到用户自己开着的 Steam：换成假的那两个，换不干净就不跑
    sed -e "s/platform\.steam\.PB\[Z\]\.exe/$game/" -e "s/common\.PB\[Z\]\.\*PBZ\.exe/kgdnon[e]-$id/" -e "s#ProjectPB\[Z\]/Binaries#kgdnon[e]2-$id#" \
        -e "s/\[Ss\]team\\\\\.exe/$steam/" "$root/tools/milestones/M7b.sh" > "$tree/tools/milestones/M7b.sh"
    chmod +x "$tree/tools/milestones/M7b.sh"
    if grep -q 'PB\[Z\]\|\[Ss\]team' "$tree/tools/milestones/M7b.sh"; then echo "FAIL ${name}：M7b.sh 里还有真的样子，没跑"; exit 1; fi
    export GPU_LOCK=$FAKE/lock KEAINIE_HOME=$FAKE/home GAME_TOOLS=$FAKE/tools PATH=$FAKE/bin:$PATH
    export M7B_KEAINIE=$FAKE/bin/keainie M7B_ENV=假环境 M7B_SAVES=$FAKE/none M7B_MENU=true M7B_ROUNDS=1 M7B_SECONDS=3 M7B_FPS=5 M7B_GPU_MS=16 M7B_PAUSES=999
    echo auto > "$FAKE/graphics"
    fakes
}
# shellcheck disable=SC2016 # 里面的变量等它运行时再展开
fakes() {
    fake() { cat > "$1" && chmod +x "$1"; } # 从标准输入
    printf '#!/bin/sh\nexit 0\n' | fake "$tree/target/gpu-health/check"
    # 5 秒以上的等按十分之一算；要照真的钟等的那几样给 REAL_TIME=1
    printf '#!/bin/sh\n[ -n "${REAL_TIME:-}" ] && exec /bin/sleep "$1"\nexec /bin/sleep "$(awk -v t="$1" "BEGIN { print (t >= 5 ? t / 10 : t) }")"\n' | fake "$FAKE/bin/sleep"
    printf '#!/bin/sh\nfor last; do :; done\n: > "$last"\n' | tee "$FAKE/bin/sips.part" | fake "$FAKE/bin/screencapture"
    printf '#!/bin/sh\nwhile [ $# -gt 0 ]; do [ "$1" != --out ] || : > "$2"; shift; done\n' | fake "$FAKE/bin/sips"
    rm "$FAKE/bin/sips.part"
    printf '#!/bin/sh\nif [ -e "$FAKE/fat" ]; then echo "Footprint: 25 GB"; else echo "Footprint: 1.0 GB"; fi\n' | fake "$FAKE/bin/footprint"
    printf '#!/bin/sh\n[ -e "$FAKE/full" ] || exec /bin/df "$@"\necho "Filesystem 1M-blocks Used Available Capacity Mounted on"\necho "/dev/fake 470000 469700 300 100%% /"\n' | fake "$FAKE/bin/df"
    # 别的活留下的僵尸程序不关这里的事；看门狗要的那几个照旧
    printf '#!/bin/sh\n[ "$1" != -axo ] || exit 0\nexec /bin/ps "$@"\n' | fake "$FAKE/bin/ps"
    # 看门狗起来以前先数编译服务：让它慢，看「还没写进程号就叫停」
    printf '#!/bin/sh\ncase "$*" in *MTLCompilerService*) [ ! -e "$FAKE/slow" ] || { rm -f "$FAKE/slow"; /bin/sleep 3; } ;; esac\nexec /usr/bin/pgrep "$@"\n' | fake "$FAKE/bin/pgrep"
    # 同上，慢在里头那条命令已经起了、进程号还没写
    printf '#!/bin/sh\n[ ! -e "$FAKE/slow-job" ] || { rm -f "$FAKE/slow-job"; /bin/sleep 8; }\nexec /bin/bash "$@"\n' | fake "$FAKE/bin/bash"
    fake "$FAKE/bin/keainie" << KEAINIE
#!/bin/bash
running() { /usr/bin/pgrep -f "$game|$steam" > /dev/null; }
case "\$1 \${2:-}" in
"env list") printf '{"envs": [{"name": "假环境", "graphics": "%s"}]}\n' "\$(cat "\$FAKE/graphics")" ;;
"env set")
    [ ! -e "\$FAKE/stop-early" ] || : > "\$FAKE/round/stop"
    ! running || { echo "环境里还有程序在运行" >&2; exit 1; }
    echo "\$5" > "\$FAKE/graphics"
    ;;
run*) # 真的也这样：Steam、游戏另开会话，停掉 keainie 停不掉它们
    : > "\$FAKE/launched"
    perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' "\$FAKE/kgdsteam-$id.sh" > /dev/null 2>&1 < /dev/null &
    until running; do /bin/sleep 0.2; done
    while /usr/bin/pgrep -f "$steam" > /dev/null; do /bin/sleep 0.5; done
    ;;
esac
KEAINIE
    printf '#!/bin/bash\npython3 -I "$FAKE/kgdgame-%s.py" &\nwhile :; do /bin/sleep 1; done\n' "$id" | fake "$FAKE/kgdsteam-$id.sh"
    fake "$FAKE/kgdgame-$id.py" << 'GAME'
import os, sys, time
fake = os.environ["FAKE"]
if len(sys.argv) < 2 and os.getpid() != os.getsid(0):
    os.setsid()
def now():
    return time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
def pace():  # 换上去的假着色器里写着每帧几毫秒；0 是不再交帧
    try:
        return float(open(fake + "/swap/a.metal").read() or 16)
    except (OSError, ValueError):
        return 16
n = 0
with open(os.environ["KEAINIE_D3D12_SUBMIT_LOG"], "a") as log:
    while not os.path.exists(fake + "/crash"):
        ms = pace()
        if ms == 0:
            time.sleep(.016)
            continue
        n += 1
        t = now()
        log.write(f"交 {n} 画 10 带索引画 0 间接 0 算 100 网格画 0\n钟 {n} {t - 6} {t - 5} {t - 4} {t - 1}\n完 {n}\n交帧 {n} 1 0 {t} 0.1\n上屏 {n} {t}\n")
        if os.path.exists(fake + "/chatty"):
            log.write("注 " + "x" * 400_000 + "\n")
        log.flush()
        if n > 120:
            time.sleep(ms / 1000)
GAME
    fake "$FAKE/tools/desk" << DESK
#!/bin/bash
now() { python3 -c 'import time; print("%.3f" % (time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6))'; }
case \$1 in
now) now ;;
idle) echo "\$(cat "\$FAKE/idle" 2> /dev/null || echo 999) 999" ;;
front) if [ -e "\$FAKE/behind" ]; then echo "最前面 别的程序 1"; else echo "最前面 假 游戏 \$(/usr/bin/pgrep -f "$game" | sed -n 1p)"; fi ;;
window) kill -0 "\$2" 2> /dev/null && echo "1 0 0 100 100" ;;
raise)
    [ -e "\$FAKE/behind" ] || { echo "已经在最前面"; exit 0; }
    date +%s > "\$FAKE/clicked"
    rm -f "\$FAKE/behind"
    ;;
esac
DESK
    fake "$FAKE/tools/act" << 'ACT'
#!/bin/bash
# 照 act.swift：8 秒内点过、有人在用就不发；半路有人动、游戏没了就停；被叫停先松开再走
table='' part='' ms=100
while :; do
    case $1 in
    --for) ms=$2; shift 2 ;;
    --marks) table=$2 part=$3; shift 3 ;;
    *) break ;;
    esac
done
mark() { [ -z "$table" ] || echo "$("$FAKE/tools/desk" now) $1" >> "$table"; }
off() { echo "$2" ; echo "松开" >> "$FAKE/acted"; mark 站; exit "$1"; }
trap 'off 1 被叫停' TERM INT HUP
[ ! -e "$FAKE/busy" ] || { echo "有人在用，不发"; exit 1; }
[ $(($(date +%s) - $(cat "$FAKE/clicked" 2> /dev/null || echo 0))) -ge 8 ] || { echo "有人在用，不发"; exit 1; }
echo "按下 $*" >> "$FAKE/acted"
mark "$part"
for ((t = 0; t < ms; t += 100)); do
    /bin/sleep 0.1
    kill -0 "$1" 2> /dev/null || off 1 "它不在最前面，停手"
    [ ! -e "$FAKE/touched" ] || off 1 "有人动了，停手"
done
off 0 做完
ACT
}

# ---- 小东西 ----
ok() { echo "ok   $*"; }
bad() { echo "FAIL ${name}：$*"; }
that() { # <说明> <命令>…
    local what=$1
    shift
    if "$@"; then ok "${name}：$what"; else bad "$what"; fi
}
says() { grep -q -- "$2" "$1" 2> /dev/null; }
none() { ! /usr/bin/pgrep -f "$1" > /dev/null; }
is() { [ "$1" = "$2" ] || { echo "     是「$1」，该是「$2」"; false; }; }
until_true() { # <最多几秒> <命令>…
    local end=$((SECONDS + $1))
    shift
    until "$@"; do [ $SECONDS -lt $end ] || return 1; /bin/sleep 0.2; done
}
start() { # <命令>…：自己一个进程组，像终端里跑的那样；进程号在 ${job}，说的话在 out.txt
    perl -e 'setpgrp(0, 0); exec @ARGV or die' "$@" > "$FAKE/out.txt" 2>&1 < /dev/null &
    job=$!
}
gone() { ! kill -0 "$job" 2> /dev/null; }
ends() { # <最多几秒>：等它退，退出码在 ${code}；到时间还没退算没过
    code=没退
    until_true "$1" gone || { bad "$1 秒了还没退"; return; }
    wait "$job"
    code=$?
}
play() { # [play.sh 的选项]…：开一局
    start "$drive/play.sh" --process "$game" --also-stop "$steam" --graphics keainie-d3d12 --settle 1 --keainie "$M7B_KEAINIE" "$@" "$round" 假环境 'C:\game.exe'
}
ready() { until_true 40 [ -e "$round/ready" ] || bad "没进关卡"; }
alone() { # 不经 play.sh，自己开着假游戏，attach 上
    : > "$FAKE/submit.log"
    KEAINIE_D3D12_SUBMIT_LOG=$FAKE/submit.log python3 -I "$FAKE/kgdgame-$id.py" &
    "$drive/drive.sh" "$round" attach "$game" "" "$FAKE/submit.log"
    until_true 10 [ -s "$FAKE/submit.log" ]
}
acting() { says "$FAKE/acted" 按下; }
tidy() { # 这一样起的都停掉：进程组、和另开会话的（命令行里都带着盒子的路径）
    local pid
    [ -z "${job:-}" ] || kill -9 -- "-$job" 2> /dev/null
    for pid in $(/usr/bin/pgrep -f "$FAKE/"); do kill -9 "$pid" 2> /dev/null; done
}

# ---- 一样一样 ----
case_swap() { # 换上去的着色器回不到原来那份：和平常的混着比、两边换的不一样多，都不许开始量
    alone
    mkdir -p "$FAKE/swap" "$FAKE/new" "$FAKE/old" "$FAKE/more"
    printf '%s\n' "$FAKE/swap" > "$round/swap"
    touch "$FAKE/new/a.metal" "$FAKE/old/a.metal" "$FAKE/more/a.metal" "$FAKE/more/b.metal"
    start "$drive/ab.sh" --seconds 1 "$round" 1 base= "new=@$FAKE/new"
    ends 20
    that "平常的和换着色器的混着比，不量" is "$code" 2
    that "说为什么" says "$FAKE/out.txt" 回不到
    start "$drive/ab.sh" --seconds 1 "$round" 1 'tidy=tidy 0' "new=@$FAKE/new"
    ends 20
    that "改开关的和换着色器的混着比，不量" is "$code" 2
    start "$drive/ab.sh" --seconds 1 "$round" 1 "old=@$FAKE/old" "new=@$FAKE/more"
    ends 20
    that "两边的着色器不一样多，不量" is "$code" 2
    that "说多了哪个" says "$FAKE/out.txt" b.metal
    that "一个都没换上去" is "$(ls "$FAKE/swap")" ""
    start "$drive/ab.sh" --seconds 1 "$round" 1 "old=@$FAKE/old" "new=@$FAKE/new"
    ends 30
    that "都是换着色器的、一样多，照量" is "$code" 0
    that "完了说留着哪一份" says "$FAKE/out.txt" "留着 new"
    start "$drive/ab.sh" --seconds 1 "$round" 1 one= 'two=tidy 0'
    ends 30
    that "换过以后再比开关，提醒不是平常的着色器" says "$FAKE/out.txt" 换过着色器
}
swap_ready() { # 开好假游戏，两份假着色器：old、new
    alone
    mkdir -p "$FAKE/swap" "$FAKE/new" "$FAKE/old"
    printf '%s\n' "$FAKE/swap" > "$round/swap"
    echo 16 > "$FAKE/old/a.metal"
}
rate() { # <名>：out.txt 里「合起来 <名>」那一行的帧率，取整
    sed -n "s/^合起来 $1：\([0-9]*\).* 帧.*/\1/p" "$FAKE/out.txt"
}
case_ab_again() { # 同一局里改了着色器、名字没换，再量一次：只算这一次的，不和上一次的混在一起平均
    swap_ready
    echo 10 > "$FAKE/new/a.metal"
    start "$drive/ab.sh" --seconds 1 "$round" 2 "old=@$FAKE/old" "new=@$FAKE/new"
    ends 60
    that "头一次量完了" is "$code" 0
    that "头一次的数是快的" [ "$(rate new)" -gt 20 ]
    echo 100 > "$FAKE/new/a.metal" # 改坏了：一秒最多 10 帧
    start "$drive/ab.sh" --seconds 1 "$round" 2 "old=@$FAKE/old" "new=@$FAKE/new"
    ends 60
    that "第二次量完了" is "$code" 0
    that "第二次的数跟着改过的走（$(rate new) 帧/秒）" [ "$(rate new)" -le 11 ]
    start "$drive/ab.sh" --seconds 1 "$round" 1 "old=@$FAKE/old" "new=@$FAKE/new"
    ends 60
    that "只量一轮，也只打这一次的" is "$(grep -c "^new：" "$FAKE/out.txt")" 1
}
case_ab_dark() { # 换上去以后不再交帧：要说出是哪一种、答 1，不许当成量完了
    local both=("old=@$FAKE/old" "new=@$FAKE/new")
    swap_ready
    echo 0 > "$FAKE/new/a.metal"
    start "$drive/ab.sh" --seconds 1 "$round" 2 "${both[@]}"
    ends 60
    that "量两轮，答 1" is "$code" 1
    that "说 new 没画面" says "$FAKE/out.txt" "^new：2 轮里只有 0 轮"
    that "有画面的照样打" says "$FAKE/out.txt" "^合起来 old："
    start "$drive/ab.sh" --seconds 1 "$round" 1 "${both[@]}"
    ends 60
    that "量一轮，答 1" is "$code" 1
    that "量一轮也说" says "$FAKE/out.txt" "^new：1 轮里只有 0 轮"
    start "$drive/ab.sh" --seconds 1 "$round" 1 "new=@$FAKE/new"
    ends 60
    that "一段画面都没有，答 1" is "$code" 1
    echo "交 1 画 1" > "$FAKE/submit.log" # 记录里连一帧都没有：frames.py 自己就算不了
    start "$drive/ab.sh" --seconds 1 "$round" 1 "new=@$FAKE/new"
    ends 60
    that "算不了，答 1" is "$code" 1
    that "算不了，说为什么" says "$FAKE/out.txt" "没有交过帧"
}
case_pass() { # 顺顺利利的一局：答 0，设置还原，什么都不留
    start "$tree/tools/milestones/M7b.sh" "$FAKE/out"
    ends 90
    that "答 0" is "$code" 0
    that "设置还原" is "$(cat "$FAKE/graphics")" auto
    that "游戏、Steam 都停了" none "$game|$steam"
    that "没有欠账留下" is "$(find "$FAKE/home" -type f)" ""
}
case_saves_private() { # 在仓库根目录跑，不说结果放哪：留的那份存档（文件夹名里有账号）、截图不许 git add -A 就进提交
    local save=saves/player-one/slot.sav
    M7B_SAVES=$FAKE/saves
    mkdir -p "$FAKE/${save%/*}" "$tree/m7b-1224-0100/${save%/*}"
    echo 1 | tee "$FAKE/$save" > "$tree/m7b-1224-0100/$save" # 后一个：以前跑的，放在仓库里
    cp "$root/.gitignore" "$tree/"
    git -C "$tree" init -q
    cd "$tree" || exit 1
    M7B_ENV=没有的 start tools/milestones/M7b.sh # 留完存档才看有没有这个环境
    ends 30
    that "没有这个环境，答 2" is "$code" 2
    that "存档留在 target 里" [ -n "$(find "$tree/target/m7b" -path "*/$save")" ]
    that "git 看不见" is "$(git status --porcelain -uall | grep -c "slot.sav\|play.txt")" 0
}
case_crash() { # 打到一半游戏崩了：没过，不是没验成
    M7B_SECONDS=20 start "$tree/tools/milestones/M7b.sh" "$FAKE/out"
    until_true 60 says "$FAKE/acted" "M20" || bad "没打起来"
    : > "$FAKE/crash"
    ends 40
    that "答 1" is "$code" 1
    that "说是游戏没了" says "$FAKE/out.txt" "没过.*游戏没了"
}
case_touched() { # 打到一半有人碰键鼠：没验成
    M7B_SECONDS=20 start "$tree/tools/milestones/M7b.sh" "$FAKE/out"
    until_true 60 says "$FAKE/acted" "M20" || bad "没打起来"
    : > "$FAKE/touched"
    ends 40
    that "答 2" is "$code" 2
    that "说是有人在用" says "$FAKE/out.txt" "没验成.*有人"
}
case_told() { # 打到一半有人叫收局：游戏是我们停的，不能说它崩了
    M7B_SECONDS=20 start "$tree/tools/milestones/M7b.sh" "$FAKE/out"
    until_true 60 says "$FAKE/acted" "M20" || bad "没打起来"
    : > "$FAKE/out/round/stop"
    ends 40
    that "答 2" is "$code" 2
}
case_busy() { # 到主菜单时有人在用电脑，没替他按：没验成
    echo 3 > "$FAKE/idle"
    M7B_LOAD=1 M7B_ROUNDS=1 M7B_SECONDS=1 M7B_LEVEL='5 900' start "$tree/tools/milestones/M7b.sh" "$FAKE/out"
    ends 60
    that "没按键" none_acted
    that "答 2" is "$code" 2
    that "说是有人在用" says "$FAKE/out.txt" "没验成.*有人在用电脑"
}
none_acted() { [ ! -s "$FAKE/acted" ]; }
case_queue() { # 还在排队就取消：前面的人放了锁，游戏也不许自己开起来
    /bin/sleep 300 &
    local holder=$!
    mkdir "$GPU_LOCK" && echo $holder > "$GPU_LOCK/owner"
    start "$@" "$tree/tools/milestones/M7b.sh" "$FAKE/out"
    until_true 20 says "$FAKE/out.txt" 开游戏
    /bin/sleep 1
    [ $# = 0 ] || kill "$(/usr/bin/pgrep -P "$job" -x cat)"
    kill "$(/usr/bin/pgrep -f "^/bin/bash $tree/tools/milestones/M7b.sh" | head -1)"
    ends 15
    that "答 2" is "$code" 2
    { kill $holder; wait $holder; } 2> /dev/null
    rm -f "$GPU_LOCK/owner"
    rmdir "$GPU_LOCK"
    /bin/sleep 4
    that "锁放了以后没开游戏" [ ! -e "$FAKE/launched" ]
    that "没有人还在排队" none "$tree/tools/gpu-health/queue.sh"
}
# shellcheck disable=SC2016 # 里头那层 bash 自己展开
case_queue_pipe() { # 同上，接着管道（M7b.sh | tee）：Ctrl-C 先停掉了读的那头，说不出话也要把取消传下去
    case_queue /bin/bash -c '"$@" | cat; exit "${PIPESTATUS[0]}"' M7b
}
case_queue_running() { # 排到了、跑着：停排队的那个，里头的也停，锁放掉
    start "$tree/tools/gpu-health/queue.sh" -- /bin/bash -c 'trap "echo 收到; exit 7" TERM; echo 跑着; while :; do /bin/sleep 0.2; done' "$FAKE/inner"
    until_true 10 says "$FAKE/out.txt" 跑着
    kill "$job"
    ends 10
    that "里头的收到了" says "$FAKE/out.txt" 收到
    that "答里头的退出码" is "$code" 7
    that "锁放了" [ ! -e "$GPU_LOCK" ]
}
case_stop_early() { # 局的文件夹刚建好就叫停：不许卡住，也不用把游戏开起来
    : > "$FAKE/stop-early"
    play
    ends 40
    that "答 1" is "$code" 1
    that "没开游戏" [ ! -e "$FAKE/launched" ]
    that "设置还原" is "$(cat "$FAKE/graphics")" auto
}
case_stop_slow() { # 看门狗刚起、还没写里头的进程号就叫停
    : > "$FAKE/slow"
    play
    until_true 30 says "$round/play.txt" 开了 || bad "没开起来"
    : > "$round/stop"
    ends 40
    that "答 1" is "$code" 1
    that "游戏、Steam 都停了" none "$game|$steam"
    that "设置还原" is "$(cat "$FAKE/graphics")" auto
}
case_stop_slow_job() { # 里头那条命令起了、进程号还没写就叫停：不等它写就收，它过一会儿自己把游戏开起来
    : > "$FAKE/slow-job"
    play
    until_true 30 [ ! -e "$FAKE/slow-job" ] || bad "没开起来" # 它一起来就删掉这个，再慢吞吞地往下走
    : > "$round/stop"
    ends 40
    that "答 1" is "$code" 1
    /bin/sleep 6
    that "收完以后没有冒出来" none "$game|$steam"
}
case_group() { # 整组收到 TERM（timeout 到时间、终端关掉）：看门狗当场没了，游戏在别的会话里，要有人停
    play
    ready
    kill -TERM -- "-$job"
    ends 60
    that "答 1" is "$code" 1
    that "游戏、Steam 都停了" none "$game|$steam"
    that "设置还原" is "$(cat "$FAKE/graphics")" auto
    that "查过 GPU" says "$round/play.txt" "查 GPU"
}
case_died() { # 机器死了、play.sh 被 kill -9：下一局先把环境原来的设置还回去
    local pid first
    play
    until_true 30 [ -e "$FAKE/launched" ]
    kill -9 -- "-$job"
    wait "$job" 2> /dev/null
    until_true 5 pgrep -f "$game" > /dev/null
    for pid in $(/usr/bin/pgrep -f "$game|$steam"); do kill -9 "$pid"; done
    first=$(cat "$FAKE/graphics")
    that "（先看清楚）上一局把设置留在了半路" is "$first" keainie-d3d12
    round=$FAKE/round2
    play
    ready
    : > "$round/stop"
    ends 40
    that "说出来" says "$round/play.txt" "上一局.*auto"
    that "设置是最早的那个" is "$(cat "$FAKE/graphics")" auto
}
case_died_changed() { # 同上，可用户后来自己改过：听用户的
    mkdir -p "$KEAINIE_HOME/build/game-drive"
    echo "auto keainie-d3d12" > "$KEAINIE_HOME/build/game-drive/假环境.graphics"
    echo dxmt > "$FAKE/graphics"
    play
    ready
    : > "$round/stop"
    ends 40
    that "答 0" is "$code" 0
    that "设置是用户后来改的那个" is "$(cat "$FAKE/graphics")" dxmt
}
case_keep_quit() { # 用户接手，自己退的游戏：答 0
    play
    ready
    "$drive/drive.sh" "$round" keep
    /bin/sleep 3
    : > "$FAKE/crash"
    ends 40
    that "答 0" is "$code" 0
}
case_keep_fat() { # 用户接手以后内存保险停了游戏：不是他自己退的，要说
    play
    ready
    "$drive/drive.sh" "$round" keep
    : > "$FAKE/fat"
    ends 60
    that "答 1" is "$code" 1
    that "说是内存保险停的" says "$round/play.txt" "内存保险.*停"
}
case_keep_log() { # 用户接手以后记录不许一直长；磁盘不够只提醒，不关用户的游戏
    play --log-mb 1
    ready
    "$drive/drive.sh" "$round" keep
    /bin/sleep 3
    : > "$FAKE/chatty"
    until_true 20 says "$round/play.txt" "交完记录.*清" || bad "记录满了没清"
    rm "$FAKE/chatty"
    small() { [ "$(stat -f %z "$round/submit.log" 2> /dev/null || echo 9999999)" -lt 2000000 ]; }
    until_true 10 small || bad "记录还是那么大"
    : > "$FAKE/full"
    until_true 10 says "$round/play.txt" "磁盘只剩" || bad "磁盘不够没说"
    /bin/sleep 3
    that "没关用户的游戏" /usr/bin/pgrep -qf "$game"
    that "卡住的保险没认错" [ ! -s "$round/stall.txt" ]
    that "只说一遍" is "$(grep -c "磁盘只剩" "$round/play.txt")" 1
    : > "$FAKE/crash"
    ends 40
    that "答 0" is "$code" 0
}
case_stall() { # 记录清空重记以后，卡住的保险不许把清掉的当成没做完，也不许从此看不见
    local log=$FAKE/stall.log
    echo "交 1 画 1" > "$log"
    start python3 -I "$tree/tools/gpu-health/stall.py" "$log" 3 "kgdnon[e]-$id"
    /bin/sleep 2
    : > "$log"
    /bin/sleep 1.5
    printf '交 2 画 1\n完 2\n' >> "$log"
    /bin/sleep 4
    if says "$FAKE/out.txt" 卡住了; then bad "清掉的那条被当成卡住了"; else ok "${name}：清掉的那条不算卡住"; fi
    echo "交 3 画 1" >> "$log"
    ends 10
    that "后来真卡住的看得见" says "$FAKE/out.txt" "交 3"
}
case_crash_stop() { # 崩了才叫的收局：不能算收得干净
    play
    ready
    : > "$FAKE/crash"
    until_true 5 none "$game"
    : > "$round/stop"
    ends 40
    that "答 1" is "$code" 1
}
case_steam_gone() { # 看门狗里头那条自己退了（Steam 没了），游戏跟着被停：不算收得干净
    play
    ready
    kill -9 "$(/usr/bin/pgrep -f "$steam")"
    ends 40
    that "答 1" is "$code" 1
    that "设置还原" is "$(cat "$FAKE/graphics")" auto
}
case_full() { # 我们自己量的时候磁盘不够了：收局，说为什么
    play
    ready
    : > "$FAKE/full"
    ends 40
    that "答 1" is "$code" 1
    that "说磁盘不够" says "$round/play.txt" "磁盘只剩 300 MB"
}
case_full_before() { # 开局以前磁盘就不够：不开
    : > "$FAKE/full"
    play
    ends 20
    that "答 3" is "$code" 3
    that "没开游戏" [ ! -e "$FAKE/launched" ]
}
case_drive_killed() { # 只停 drive.sh：发键鼠的跟着停、松开
    alone
    start "$drive/drive.sh" "$round" mix 打 20
    until_true 20 acting
    kill "$job"
    ends 5
    that "答 1" is "$code" 1
    that "发键鼠的停了" none "$FAKE/tools/act"
    that "松开了" says "$FAKE/acted" 松开
}
case_ab_killed() { # 只停 ab.sh，一样
    alone
    start "$drive/ab.sh" --seconds 20 "$round" 1 one= 'two=tidy 0'
    until_true 20 acting
    kill "$job"
    ends 5
    that "发键鼠的停了" none "$FAKE/tools/act"
    that "控制文件清空了" is "$(cat "$FAKE/submit.log.ctl")" ""
}
case_milestone_killed() { # 只停 M7b.sh，一样，再把局收干净
    M7B_SECONDS=30 start "$tree/tools/milestones/M7b.sh" "$FAKE/out"
    until_true 60 says "$FAKE/acted" "M20" || bad "没打起来"
    kill "$job"
    until_true 3 none "$FAKE/tools/act" || bad "发键鼠的 3 秒还没停"
    ends 40
    that "答 2" is "$code" 2
    that "游戏、Steam 都停了" none "$game|$steam"
    that "设置还原" is "$(cat "$FAKE/graphics")" auto
}
case_raise() { # 叫到最前面要真点一下：接着打的时候不许把这一下当成有人在用；真有人在用就不点
    export REAL_TIME=1
    alone
    : > "$FAKE/behind"
    echo 3 > "$FAKE/idle"
    start "$drive/drive.sh" "$round" raise
    ends 10
    that "有人在用，不点" [ ! -e "$FAKE/clicked" ]
    that "答 1" is "$code" 1
    rm "$FAKE/idle"
    start "$drive/drive.sh" "$round" raise
    ends 20
    that "没人在用，点了" [ -e "$FAKE/clicked" ]
    start "$drive/drive.sh" "$round" mix 打 1
    ends 20
    that "接着打得起来" is "$code" 0
    local before=$SECONDS
    start "$drive/drive.sh" "$round" raise
    ends 10
    that "已经在最前面就不等" [ $((SECONDS - before)) -lt 4 ]
}
case_no_temp() { # 临时文件夹建不出来（磁盘满、TMPDIR 指着已经没了的）：当场停，不许把当前文件夹当成临时文件夹用完删掉
    mkdir "$FAKE/here"
    echo 要紧的 > "$FAKE/here/keep.txt"
    cd "$FAKE/here" || exit 1
    TMPDIR=$FAKE/missing start "$drive/test.sh" stall
    ends 60
    that "不答 0" [ "$code" != 0 ]
    that "没说都过" is "$(grep -c 都过 "$FAKE/out.txt")" 0
    that "当前文件夹还在，里头没多东西" is "$(ls -A "$FAKE/here" 2>&1)" keep.txt
}
case_hangup() { # 真的 act：终端关掉（HUP）也走到「松开」那一段。动作排在一分钟以后，什么都不会发出去
    command -v swiftc > /dev/null || { echo "跳过 ${name}：没有 swiftc"; return; }
    swiftc -o "$FAKE/act" "$drive/act.swift" || { bad "编不过"; return; }
    /bin/sleep 60 &
    local target=$!
    start "$FAKE/act" --marks "$FAKE/marks.txt" 段 "$target" k49@60000+10
    # 刚编好的程序头一回开，机器忙时要好几秒：等它记了段名（这时已经接得住 HUP）再发，别拿秒数猜。有人在用它就自己退了，不记
    decided() { gone || says "$FAKE/marks.txt" ' 段$'; }
    until_true 40 decided || bad "act 没起来"
    gone || kill -HUP "$job" 2> /dev/null
    ends 20
    { kill $target; wait $target; } 2> /dev/null
    if says "$FAKE/out.txt" 有人; then echo "跳过 ${name}：有人在用电脑，act 不肯跑"; return; fi
    that "答 1" is "$code" 1
    that "记了「站」，走到松开那一段了" says "$FAKE/marks.txt" 站
}
case_moved() { # 真的 act：开始以前有人只挪了鼠标，也不发；是自己上一段挪的，照发。动作排在一分钟以后，什么都不会发出去
    command -v swiftc > /dev/null || { echo "跳过 ${name}：没有 swiftc"; return; }
    swiftc -o "$FAKE/act" "$drive/act.swift" || { bad "编不过"; return; }
    /bin/sleep 90 &
    local target=$! table=$FAKE/marks.txt
    begins() { # <鼠标几秒前动过> <上一段几秒前停的，- 是没有> [act 的选项]…：发不发
        local moved=$1 stopped=$2
        shift 2
        rm -f "$table"
        [ "$stopped" = - ] || awk -v now="$("$FAKE/tools/desk" now)" -v ago="$stopped" 'BEGIN { printf "%.3f 上一段\n%.3f 站\n", now - 60000, now - ago * 1000 }' > "$table"
        ACT_MOVED=$moved start "$FAKE/act" "$@" "$target" k49@60000+10
        until_true 40 decided || bad "act 没起来"
        gone || kill -HUP "$job"
        ends 20
        ! says "$FAKE/out.txt" "有人在用，" || busy=1 # 真有人在按键：这一样验不了
        ! says "$FAKE/out.txt" "不是我们挪的"
    }
    decided() { gone || says "$table" ' 段$'; } # 不发就退了，发就先记段名
    refuses() { ! begins "$@"; }
    local busy=0 said
    said=$(
        that "没有上一段，3 秒前动过，不发" refuses 3 - --marks "$table" 段
        that "没有时刻表（play.sh 过菜单），不发" refuses 3 -
        that "上一段停了以后又动过，不发" refuses 1 3 --marks "$table" 段
        # 停的时刻写晚三十秒：act 起得慢，也还算挪完才停的
        that "是上一段自己挪的，照发" begins 3 -30 --marks "$table" 段
        that "段名记进去了" says "$table" ' 段$'
        that "早就没动了，照发" begins 20 - --marks "$table" 段
        [ $busy = 0 ] || echo "跳过 ${name}：有人在用电脑，act 不肯跑"
    )
    { kill $target; wait $target; } 2> /dev/null
    if grep -q "^跳过" <<< "$said"; then grep "^跳过" <<< "$said"; else echo "$said"; fi
}

all=$(declare -F | sed -n 's/^declare -f case_//p')
[ $# -gt 0 ] || set -- $all
for one in "$@"; do
    declare -F "case_$one" > /dev/null || { echo "没有 ${one}，有：$(echo $all)" >&2; exit 2; }
done
for one in "$@"; do
    (
        box "$one"
        trap tidy EXIT
        "case_$one"
    ) > "$work/$one.txt" 2>&1 &
done
wait
fails=0
for one in "$@"; do
    cat "$work/$one.txt"
    if grep -q "^FAIL" "$work/$one.txt"; then
        fails=$((fails + 1))
        for said in "$work/$one/out.txt" "$work/$one"/round*/play.txt "$work/$one/out/play.txt"; do [ ! -s "$said" ] || { echo "     -- ${said#"$work"/}"; sed 's/^/     /' "$said" | tail -15; }; done
    fi
done
case ${work##*/} in
game-drive-test.*) rm -rf "${work:?}" ;;
*) echo "临时文件夹不对，不删：$work" >&2; exit 1 ;;
esac
[ "$fails" = 0 ] && echo "都过" || { echo "$fails 样没过"; exit 1; }
