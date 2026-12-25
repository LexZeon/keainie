#!/bin/bash
# SPDX-License-Identifier: MIT
# wrong.py、one.sh、take-section.py、窗口题分三份跑（halves.sh、wscore.awk、round.sh）的自测：退出码有人拿去接「&& 下一步」，没比成、没跑好的不许答 0；丢下没插的题要说出来。
#   tools/base-round/test.sh        用假底座、假日志，在临时文件夹里跑，不碰仓库里的答案，几秒
set -u
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/base-round-test.XXXXXX") || exit 1
trap 'rm -rf "${work:?}"' EXIT
mkdir -p "$work/tree/tools" "$work/answers" "$work/empty" "$work/out"
cp -R "$here" "$work/tree/tools/base-round" # take-section.py 按自己在哪找存的答案，--add 会改它们
tools=$work/tree/tools/base-round
fails=0
# check <说明> <该答几> <输出里要有的字，空的不看> <命令>…
check() {
    local name=$1 code=$2 want=$3 got=0 out
    shift 3
    out=$("$@" 2>&1) || got=$?
    if [ "$got" = "$code" ] && { [ -z "$want" ] || printf '%s\n' "$out" | grep -q -- "$want"; }; then
        echo "ok   $name"
    else
        echo "FAIL ${name}（答 ${got}，该答 ${code}，要有「${want}」）"
        printf '%s\n' "$out" | sed 's/^/     /'
        fails=$((fails + 1))
    fi
}

printf 'Z/a\t1\nZ/b\t2\n' | tee "$work/answers/windows-2022.tsv" > "$work/answers/windows-2025.tsv"
printf 'Z/a\t1\nZ/b\t3\n' > "$work/ours.tsv"
wrong() { python3 -I "$tools/wrong.py" "$@"; }
check "wrong.py：全对答 0" 0 "1 道，没对 0 道" wrong "$work/ours.tsv" "$work/answers" Z/a
check "wrong.py：有没对的答 1" 1 "2 道，没对 1 道" wrong "$work/ours.tsv" "$work/answers" Z/
check "wrong.py：题名前缀写错，一道都没比，不算全对" 2 "一道都没比" wrong "$work/ours.tsv" "$work/answers" z/a
check "wrong.py：文件夹里没有标准答案，不算全对" 2 "一道都没比" wrong "$work/ours.tsv" "$work/empty" Z/a

# 假底座：照样答题，最后怎么退由 FAKE_END 说
# shellcheck disable=SC2016 # 里面的变量等它运行时再展开
printf '#!/bin/sh\nprintf "Z/a\\t1\\nZ/b\\t%%s\\n" "${FAKE_ANSWER:-2}"\neval "${FAKE_END:-exit 0}"\n' > "$work/base"
chmod +x "$work/base"
: > "$work/x.exe"
echo 'int main(void) { return 0 ' > "$work/bad.c"
export KEAINIE_BASE_RT=$work TRY_BASE=$work/base
one() { "$tools/one.sh" "$1" "$work/answers" "${2:-Z/}"; }
check "one.sh：全对、好好退出，答 0" 0 "2 道，没对 0 道" one "$work/x.exe"
FAKE_ANSWER=9 check "one.sh：有没对的答 1" 1 "没对 1 道" one "$work/x.exe"
# shellcheck disable=SC2016 # 同上
FAKE_END='kill -SEGV $$' check "one.sh：题都答对了，收尾时崩了，不算全对" 1 "没好好退出" one "$work/x.exe"
FAKE_END='exit 3' check "one.sh：题都答对了，退出码不是 0，不算全对" 1 "没好好退出" one "$work/x.exe"
check "one.sh：编不过，说没跑起来" 2 "没跑起来" one "$work/bad.c"
check "one.sh：题名前缀写错，不算全对" 2 "一道都没比" one "$work/x.exe" z/

# 两次运行的假日志：n1 两次不一样；n2 稳；n3 只有一版答了；old 是存过的，不稳也不用再报
answers=$work/tree/tools/nt-answers/zz
mkdir -p "$answers"
printf 'Z/old\t1\nEND\t\n' | tee "$answers/windows-2022.tsv" > "$answers/windows-2025.tsv"
run() { # <哪个文件> <n1 的答案>
    local version line
    for version in windows-2022 windows-2025; do
        for line in "==== 答案 zz $version ====" "Z/old	$2" "Z/n1	$2" "Z/n2	2" ${3:+"$([ $version = windows-2022 ] && echo "$3" || echo "END	")"} "END	" "==== 答案结束 ===="; do
            printf '答题\t第一步\t2026-12-23T00:00:00Z %s\n' "$line"
        done
    done > "$work/$1"
}
run l1 5 "Z/n3	1"
run l2 7 "Z/n3	1"
take() { python3 -I "$tools/take-section.py" "$work/l1" zz "$work/out" --again="$work/l2" "$@"; }
check "take-section.py：两次答得不一样的新题，说出是哪几道" 0 "运行答得不一样的.*Z/n1" take
check "take-section.py：给了 --only 也说" 0 "运行答得不一样的.*Z/n1" take --only=Z/n
check "take-section.py：--add 丢下不稳的，说是哪几道" 0 "没插.*Z/n1" take --add
check "take-section.py：--add 丢下只有一版答了的，也说" 0 "没插.*Z/n3" take --add
check "take-section.py：稳的插进去了" 0 "Z/n2	2" cat "$answers/windows-2022.tsv"
check "take-section.py：不稳的没插" 1 "" grep -q "Z/n1" "$answers/windows-2025.tsv"

# 窗口题分三份跑，一份一个进程：哪一份没跑完都要说出来，分数不许反而好看，半行不许当答案
nt=$work/tree/tools/nt-answers
mkdir -p "$nt/window" "$work/half"
cp "$here/../nt-answers/answers.sh" "$here/../nt-answers/halves.sh" "$nt/"
printf 'Window/a\t1\nWindow/b\t2\nEND\tok\nWindow/c\t3\nWindow/d\t4\nWindow/e\t5\n' | tee "$nt/window/windows-2022.tsv" > "$nt/window/windows-2025.tsv"
half() { # <哪一份> <退出码> <printf 的样子>
    # shellcheck disable=SC2059 # 就是要它展开
    printf "$3" > "$work/half/w-$1.out"
    echo "$2" > "$work/half/w-$1.code"
}
halves() { "$nt/halves.sh" "$work/half/w"; }
joined() { halves 2> /dev/null; }
score() { joined > "$work/half/w.out"; awk -f "$tools/wscore.awk" "$work/half/w.out" "$nt"/window/windows-*.tsv; }
half first 0 'Window/a\t1\nWindow/b\t2\nEND\tok\n'
half rest 0 'Window/c\t3\nWindow/d\t9\nEND_rest\tok\n'
half last 0 'Window/e\t5\nEND_last\tok\n'
check "三份都跑完：接起来，答 0" 0 "Window/d	9" halves
check "三份都跑完：没有多话" 0 "^8$" sh -c '"$1/halves.sh" "$2" 2>&1 | grep -c .' _ "$nt" "$work/half/w"
check "三份都跑完的分数" 0 "^5 / 6$" score
half rest 139 'Window/c\t3\nWindow/d\t4'
check "后一半死在半行：说停在哪、退出码" 1 "rest 没跑完（退出码 139），停在 Window/d" halves
check "后一半死在半行：那半行不当答案" 1 "" sh -c '"$1/halves.sh" "$2" 2> /dev/null | grep "^Window/d	"' _ "$nt" "$work/half/w"
check "后一半没跑完：没答的算在一共里" 0 "^5 / 6（没答 1 道）" score
half rest 5 ''
check "后一半一开门就崩" 1 "rest 没跑完（退出码 5），一道都没答" halves
check "后一半一开门就崩的分数" 0 "^4 / 6（没答 2 道）" score
half first 5 ''
half last 5 ''
check "三份都一道没答：不是满分" 0 "^0 / 6" score
half last 0 'Window/e\t5\nEND_last\tok\n'
half first 139 'Window/a\t1\nWindow/b\t'
half rest 0 'Window/c\t3\nWindow/d\t4\nEND_rest\tok\n'
check "前一半死在半行：不和后一半的头一题粘在一起" 0 "^Window/c	3$" sh -c '"$1/halves.sh" "$2" 2> /dev/null; :' _ "$nt" "$work/half/w"
check "前一半死在半行：那半行不当答案" 1 "" sh -c '"$1/halves.sh" "$2" 2> /dev/null | grep "^Window/b	"' _ "$nt" "$work/half/w"
half first 1 'Window/a\t1\nWindow/b\t2\nEND\tok\n'
check "答完了可没好好退出，也说" 1 "first 答完了，可没好好退出（退出码 1）" halves

# 整个 round.sh 走一遍，只跑窗口题：编译的都是假的，底座答的由 FAKE_REST 说
mkdir -p "$work/fake" "$work/tree/base" "$work/tree/tools/base-bench"
touch "$nt/probe.c" "$nt/q_x.h" "$nt/window.c" "$nt/console.c" "$work/tree/tools/base-bench/bench.c"
for name in shellcheck actionlint cc; do printf '#!/bin/sh\nexit 0\n' > "$work/fake/$name"; done
# shellcheck disable=SC2016 # 里面的变量等它运行时再展开
{
    printf '#!/bin/sh\nshift\nexec "$@"\n' > "$work/fake/timeout"
    printf '#!/bin/sh\nwhile [ $# -gt 1 ]; do [ "$1" != -o ] || : > "$2"; shift; done\n' > "$work/fake/x86_64-w64-mingw32-gcc"
    printf '#!/bin/sh\ncase "$*" in *--release*) out=$CARGO_TARGET_DIR/x86_64-apple-darwin/release; mkdir -p "$out" && cp "$FAKE_BASE" "$out/keainie-base" && : > "$out/libbase_host.dylib" ;; esac\n' > "$work/fake/cargo"
    printf '#!/bin/bash\n[ "$4" != first ] || { printf "Window/a\\t1\\nWindow/b\\t2\\nEND\\tok\\n"; exit; }\n[ "$4" != last ] || { printf "Window/e\\t5\\nEND_last\\tok\\n"; exit; }\neval "$FAKE_REST"\n' > "$work/round-base"
}
chmod +x "$work/fake"/* "$work/round-base"
round() { # <文件夹> <后一半做什么>
    PATH=$work/fake:$PATH FAKE_BASE=$work/round-base FAKE_REST=$2 ROUND_SKIP="whole whole32 console triangle rotation d3d12 game macinput pipes real tests clippy" \
        CARGO_TARGET_DIR=$work/target "$tools/round.sh" "$work/$1"
}
check "round.sh：三份都跑完，分数后面没有话" 0 "^窗口  6 / 6$" round r1 'printf "Window/c\t3\nWindow/d\t4\nEND_rest\tok\n"'
check "round.sh：后一半崩了，记分牌说是哪一份、停在哪" 0 "^窗口  5 / 6（没答 1 道）；rest 没跑完（退出码 139），停在 Window/d" round r2 'printf "Window/c\t3\nWindow/d\t"; exit 139'

# 窗口题的日志：缺了哪一份的记号，不许往标准答案里插
log() { # <哪个文件> <接好的答案>
    local version line
    for version in windows-2022 windows-2025; do
        { echo "==== 答案 window $version ===="; cat "$2"; echo "==== 答案结束 ===="; } | while IFS= read -r line; do printf '答题\t开窗口\t2026-12-23T00:00:00Z %s\n' "$line"; done
    done > "$work/$1"
}
half first 0 'Window/a\t1\nWindow/n\t7\nEND\tok\n'
half rest 0 'Window/c\t3\nWindow/d\t4\nEND_rest\tok\n'
joined > "$work/half/good"
printf 'Window/a\t1\nWindow/n\thalfWindow/c\t3\nWindow/d\t4\nEND_rest\tok\nWindow/e\t5\nEND_last\tok\n' > "$work/half/glued" # 以前直接 cat 接的
half first 139 'Window/a\t1\nWindow/n\thalf'
joined > "$work/half/broken"
half first 0 'Window/a\t1\nWindow/n\t7\nEND\tok\n'
half rest 5 ''
joined > "$work/half/alone"
for name in good glued broken alone; do log "w-$name" "$work/half/$name"; done
section() { python3 -I "$tools/take-section.py" "$work/w-$1" window "$work/out" --again="$work/w-$2" "${@:3}"; }
stored() { cat "$nt/window/windows-2022.tsv" "$nt/window/windows-2025.tsv" | cksum; }
before=$(stored)
check "take-section.py：前一半没走完，粘在一起的也不插" 1 "windows-2022 没有 END，" section glued glued --add --only=Window/
check "take-section.py：前一半没走完，不插" 1 "windows-2025 没有 END，" section broken broken --add --only=Window/
check "take-section.py：后一半没走完，不插" 1 "没有 END_rest，" section alone alone --add --only=Window/
check "take-section.py：拿来比的那一次没走完，也不插" 1 "没有 END_rest，" section good alone --add --only=Window/
check "take-section.py：只看不插的也说没走完" 0 "没有 END_rest，" section alone good
check "没走完的，标准答案一个字没动" 0 "^$before$" stored
check "take-section.py：三份都走完，照插" 0 "1 道新题" section good good --add --only=Window/
check "take-section.py：插的是整行" 0 "^Window/n	7$" cat "$nt/window/windows-2025.tsv"

[ "$fails" = 0 ] && echo "都过" || { echo "$fails 样没过"; exit 1; }
