#!/bin/bash
# SPDX-License-Identifier: MIT
# wrong.py、one.sh、take-section.py 的自测：退出码有人拿去接「&& 下一步」，没比成、没跑好的不许答 0；丢下没插的题要说出来。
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

[ "$fails" = 0 ] && echo "都过" || { echo "$fails 样没过"; exit 1; }
