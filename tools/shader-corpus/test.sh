#!/bin/bash
# SPDX-License-Identifier: MIT
# arrays.sh 的自测：翻译器变坏（翻不成、半路崩了）不许数成「数组变少了」。
#   tools/shader-corpus/test.sh     用假的着色器、假的翻译器，在临时文件夹里跑，一两秒
set -u
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/arrays-test.XXXXXX") || exit 1
trap 'rm -rf "${work:?}"' EXIT
fails=0
number=0
# check <说明> <该答几> <输出里要有的字> <翻译器>…
check() {
    local name=$1 code=$2 want=$3 got=0 out
    shift 3
    number=$((number + 1))
    out=$("$here/arrays.sh" "$work/shaders" "$work/run$number" "$@" 2>&1) || got=$?
    if [ "$got" = "$code" ] && printf '%s\n' "$out" | grep -q -- "$want"; then
        echo "ok   $name"
    else
        echo "FAIL ${name}（答 ${got}，该答 ${code}，要有「${want}」）"
        printf '%s\n' "$out" | sed 's/^/     /'
        fails=$((fails + 1))
    fi
}
# fake <名> <头一行> <缺什么> <几个数组> [翻几个以后崩掉]：假翻译器，写的 .out 和 translate.cpp 一样三段
fake() {
    cat > "$work/$1" << FAKE
#!/bin/bash
out=\$1 done=0
shift
for one in "\$@"; do
    [ "\$done" != "${5:-}" ] || kill -SEGV \$\$
    { echo "$2"; echo "missing=$3"; for ((i = 1; i <= $4; i++)); do echo "    float4 a\$i[8] = {};"; done; } > "\$out/\${one##*/}.out"
    done=\$((done + 1))
done
echo 0.001
FAKE
    chmod +x "$work/$1"
}
mkdir -p "$work/shaders/sub"
for one in a b c; do echo "$one" > "$work/shaders/$one"; done
cp "$work/shaders/a" "$work/shaders/sub/a" # 同名的只算一份
fake usual "ok=1 err= v=32 commutes=0" "" 2
fake fewer "ok=1 err= v=32 commutes=0" "" 1
fake broken "ok=0 err=看不懂 v=32 commutes=0" "" 0
fake lacking "ok=1 err= v=32 commutes=0" "甲|" 0
fake crash "ok=1 err= v=32 commutes=0" "" 1 1
check "真少了：说少了几个，答 0" 0 "3 份少了，共少 3 个；0 份多了" "$work/usual" "$work/fewer"
check "多了：点名" 0 "多了 a.out 1 → 2" "$work/fewer" "$work/usual"
check "翻不成的不算少了" 1 "0 份少了，共少 0 个；0 份多了" "$work/usual" "$work/broken"
check "翻不成的说有几份" 1 "3 份以前翻得成、现在翻不成" "$work/usual" "$work/broken"
check "缺东西的也是没翻成" 1 "3 份以前翻得成、现在翻不成" "$work/usual" "$work/lacking"
check "两边都翻不成的不算错" 0 "3 份没翻成" "$work/broken" "$work/broken"
check "翻译器半路崩了：停下，说还有几份没翻" 1 "2 份没翻" "$work/usual" "$work/crash"

[ "$fails" = 0 ] && echo "都过" || { echo "$fails 样没过"; exit 1; }
