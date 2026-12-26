#!/bin/bash
# SPDX-License-Identifier: MIT
# 编好的着色器自己存盘（base/d3d12/unix/store.h，v5-71）的比对：
#   tools/d3d12-probe/store.sh <keainie-base> <ntdll.dll> <ours.sh 用过的工作文件夹>
# 先跑过 ours.sh：用它编好的那份和它的 want.tsv。整个探针跑几遍，每一遍的答案都要和真 Windows 一样，另外：
#   冷：文件夹是空的，编一个存一个；热：第二遍不再现编，全从盘上拿（带几何着色器的也是）；坏：把档案改掉一个字节，不许用，退回现编；
#   短：档案截掉一半；乱：目录写了一半，翻译结果的文件里改掉几个字节、末尾截掉一点，坏的那几条重翻、别的照用；旧：系统版本号不同的
#   文件夹要清掉、别人的东西不许碰；换：翻译器的摘要不同的翻译结果不许读，一星期没用过的清掉；关：设成空的，什么都不写
# 再用探针的 --store（同一条管线建两回，再建三条别的，末了被 kill -9 停掉）：
#   断：四条都要存下、第二遍全拿得到（系统不许同一个档案白存一次，v5-71 因此断存过）；满：上限很小时丢的是最久没用的那格，
#   别的程序正在写的半截文件不碰，搁了很久的清掉；预：预建的那批占过了一半，总数没满也要腾它（v5-90 以前不腾，以后都存不进）
# 没考的：平常 15 毫秒的门槛（系统自己的缓存会接住，量不准）、一口气预先建的那一批单独装
set -u
base=$1 ntdll=$2 work=$3
sort "$work/want.tsv" > "$work/store-want.tsv"
[ -s "$work/store-want.tsv" ] || { echo "先跑 ours.sh"; exit 2; }
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(cd "$work" && pwd)/home || exit 1
    export KEAINIE_HOME
    rm -rf "${KEAINIE_HOME:?}"
fi
# shellcheck source=tools/d3d12-probe/rows.sh
. "$(cd "$(dirname "$0")" && pwd)/rows.sh"
shelf="$work/store" right=0 total=0
rm -rf "${work:?}/store"
mkdir -p "$shelf/别人的" "$shelf/keainie 0A0 旧的" "$shelf/keainie 备份"
uuid=00000000-1111-2222-3333-444444444444
touch "$shelf/别人的/东西" "$shelf/keainie 备份"/{照片.txt,$uuid.txt} "$shelf/keainie 0A0 旧的"/{$uuid.txt,$uuid.metalarchive,$uuid.part,names-0123456789abcdef.bin}
check() { # 名字 说明 命令…：命令答 0 算对
    local who=$1 what=$2
    shift 2
    total=$((total + 1))
    if "$@"; then right=$((right + 1)); else echo "${who}：${what} 不对"; fi
}
count() { # turned 是翻译了几个，made 是现编了几个库，took 是从盘上拿了几条管线，mesh 是里面带几何着色器的，files 是盘上几格
    made=$(grep -c '^开始 .*着色器库' "$1") took=$(grep -c '^取 ' "$1") turned=$(grep -c '^开始 .*翻译 ' "$1") mesh=$(grep -c '^取 网格' "$1")
    built=$(grep '^开始 ' "$1" | grep -v 翻译 | grep -c 管线) files=$(find "$shelf" -name '*.metalarchive' | wc -l | tr -d ' ')
}
run() { # 名字 文件夹：整个探针跑一遍，答案对不对
    rm -f "$work/store-$1.log"
    (cd "$work/run" && KEAINIE_D3D12_COMPILE_LOG="$work/store-$1.log" KEAINIE_D3D12_SHADER_STORE="$2" KEAINIE_D3D12_SHADER_STORE_MS=0 KEAINIE_D3D12_SHADER_STORE_LATE=0.2 \
        timeout 90 "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe 2> "$work/store-$1.txt" | tr -d '\r' | same | sort > "$work/store-$1.tsv")
    check "$1" 答案 cmp -s "$work/store-want.tsv" "$work/store-$1.tsv"
    count "$work/store-$1.log"
    echo "$1：翻译 $turned 个，现编 $made 个库、$built 条管线，从盘上拿 $took 条，盘上 $files 格"
}
rounds() { # 名字 [上限几兆]：--store 跑一遍，等它说建完了就强行停掉
    rm -f "$work/store-$1.log" "$work/store-$1.tsv"
    (cd "$work/run" && KEAINIE_D3D12_COMPILE_LOG="$work/store-$1.log" KEAINIE_D3D12_SHADER_STORE="$shelf" KEAINIE_D3D12_SHADER_STORE_MS=0 KEAINIE_D3D12_SHADER_STORE_LATE=0.2 \
        KEAINIE_D3D12_SHADER_STORE_MOST=${2:-} exec "$base" --ntdll-start "$ntdll" ./d3d12-probe.exe --store 700 > "$work/store-$1.tsv" 2> "$work/store-$1.txt") &
    local pid=$!
    for _ in $(seq 1 150); do
        grep -q store_rounds "$work/store-$1.tsv" 2> /dev/null && break
        sleep 0.2
    done
    kill -9 $pid
    wait $pid 2> /dev/null
    check "$1" 建成 grep -q "made=5" "$work/store-$1.tsv"
    count "$work/store-$1.log"
    echo "$1：现编 $made 个库、$built 条管线，从盘上拿 $took 条，盘上 $files 格"
}
run 冷 "$shelf"
cold_turned=$turned
check 旧 清掉旧系统的文件夹 test ! -e "$shelf/keainie 0A0 旧的"
check 旧 不碰别人的文件夹 test -e "$shelf/别人的/东西"
check 旧 名字像的也只删自己写的 test -e "$shelf/keainie 备份/照片.txt" -a ! -e "$shelf/keainie 备份/$uuid.txt"
run 热 "$shelf"
check 热 从盘上拿 test "$took" -gt 50
check 热 带几何着色器的也从盘上拿 test "$mesh" -gt 5
# 退出前 0.2 秒里编的存不下，每遍都重编；几条看机器快慢（量到过 1 条，也量到过 55 条），所以查的是重编的都在最后一成里。一条不差的看下面的「续」
first=$(awk '/^取 / || (/^开始 / && /管线/ && !/翻译/) { n++; if (/^开始/ && !at) at = n } END { print n ? (at ? int(at * 100 / n) : 100) : 0 }' "$work/store-热.log")
check 热 只重编退出前最后几样 test "$first" -ge 90
check 热 不再翻译 test "$turned" = 0
for one in "$shelf"/keainie*/*.metalarchive; do # 中间一个字节反过来
    size=$(stat -f %z "$one")
    python3 -I -c 'import sys
with open(sys.argv[1], "r+b") as f:
    f.seek(int(sys.argv[2]) // 2); b = f.read(1); f.seek(-1, 1); f.write(bytes([b[0] ^ 255]))' "$one" "$size"
done
run 坏 "$shelf"
check 坏 改过的重编 test "$made" -gt 100
for one in "$shelf"/keainie*/*.metalarchive; do truncate -s $(($(stat -f %z "$one") / 2)) "$one"; done
run 短 "$shelf"
check 短 截短的重编 test "$made" -gt 100
for one in "$shelf"/keainie*/*.txt; do truncate -s $(($(stat -f %z "$one") / 2)) "$one"; done
for one in "$shelf"/keainie*/names-*.bin; do # 每隔一万字节反一个，末尾截掉 100 个
    python3 -I -c 'import sys
data = bytearray(open(sys.argv[1], "rb").read()[:-100])
for at in range(5000, len(data), 10000): data[at] ^= 255
open(sys.argv[1], "wb").write(data)' "$one"
done
run 乱 "$shelf"
check 乱 写了一半的目录不用 test "$made" -gt 100
check 乱 坏的重翻 test "$turned" -gt 1
check 乱 没坏的照用 test "$turned" -lt $((cold_turned / 2))
run 补 "$shelf"
check 补 重翻过的又存下了 test "$turned" = 0
for one in "$shelf"/keainie*/names-*.bin; do
    cp "$one" "${one%/*}/names-0123456789abcdef.bin"
    mv "$one" "${one%/*}/names-fedcba9876543210.bin"
    touch -t 202001010000 "${one%/*}/names-0123456789abcdef.bin"
done
run 换 "$shelf"
check 换 别的翻译器的结果不读 test "$turned" = "$cold_turned"
check 换 很久没用的清掉、刚用过的留着 test "$(find "$shelf" -name names-0123456789abcdef.bin -o -name names-fedcba9876543210.bin | sed 's/.*names-//' | tr '\n' ' ')" = "fedcba9876543210.bin "
count=$(find "$shelf" -type f | wc -l)
run 关 ""
check 关 不写 test "$count" = "$(find "$shelf" -type f | wc -l)"

rm -rf "${work:?}/store"
rounds 断
rounds 续
check 续 四条都存下了 test "$made$built" = 00
# 满：四条真的是 2020 年用的，再放一格 3 兆的 2019 年用的、一格新的；上限压到装不下，只该丢 2019 年那格
folder=$(echo "$shelf"/keainie*)
fake() { # 名字 字节数 日期 [预建的=0]
    head -c "$2" /dev/zero > "$folder/$1.metalarchive"
    printf 'keainie2 %s.metalarchive %s 0 %s\nend' "$1" "$2" "${4:-0}" > "$folder/$1.txt"
    touch -t "$3" "$folder/$1.txt"
}
for one in "$folder"/*.txt; do touch -t 202001010000 "$one"; done
fake 旧格 3145728 201901010000
fake 新格 1000 "$(date +%Y%m%d%H%M)"
touch "$folder/正在写.part" "$folder/搁久了.part"
touch -t 202001010000 "$folder/搁久了.part"
rounds 满 3
check 满 用过的记成刚用过 test -z "$(find "$folder" -name "*.txt" ! -name 新格.txt ! -newermt 2021-01-01)"
check 满 丢最久没用的 test ! -e "$folder/旧格.txt" -a ! -e "$folder/旧格.metalarchive"
check 满 别的都留着 test -e "$folder/新格.txt" -a "$made$built" = 00
check 满 正在写的不碰 test -e "$folder/正在写.part"
check 满 搁久了的清掉 test ! -e "$folder/搁久了.part"
# 预：总数没满，可一口气预建的那批占过了一半（上限 6 兆，它 3.5 兆）：不腾的话，新的预建管线以后哪一局都存不进
fake 预旧 2097152 201901010000 1
fake 预新 1572864 202101010000 1
rounds 预 6
check 预 丢最久没用的预建 test ! -e "$folder/预旧.txt" -a ! -e "$folder/预旧.metalarchive"
check 预 别的都留着 test -e "$folder/预新.txt" -a -e "$folder/新格.txt" -a "$made$built" = 00
rm -rf "${work:?}/store"
echo "存盘 $right / $total"
[ "$right" = "$total" ]
