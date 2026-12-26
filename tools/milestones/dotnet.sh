#!/bin/bash
# SPDX-License-Identifier: MIT
# .NET Framework 写的程序在底座上能不能用的验收：拿运行时里 Mono 自带的 C# 编译器现编三个程序——命令行的、WinForms 的、
# WPF 的（dotnet/*.cs），64 位、32 位各一份，像人一样点按钮、打字、关窗口，看退出码、窗口里的字、画出来的像素。
# 答「.NET n / n」，全过答 0。
#
#   tools/milestones/dotnet.sh <keainie-base> <ntdll.dll> [截图放哪]
#
# 不用上网，不开 Mac 窗口、不碰真的鼠标键盘（KEAINIE_BASE_HEADLESS，键鼠和截图走 KEAINIE_BASE_STAGE）。
# C: 盘、登记项都在临时文件夹里，跑完就删。平常一分钟；每个程序从开到窗口画好几秒，顺带报出来，不算过没过。
set -u
[ $# -ge 2 ] || { sed -n 3,11p "$0"; exit 2; }
base=$1 ntdll=$2 shots=${3:-}
here=$(cd "$(dirname "$0")" && pwd)
export KEAINIE_BASE_HEADLESS=1 LC_ALL=en_US.UTF-8
good=0 all=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; good=$((good + 1)) all=$((all + 1)); }
bad() { say "  没过 $*"; all=$((all + 1)); }
same() { # 说法、该是什么、是什么
    if [ "$2" = "$3" ]; then ok "$1"; else bad "$1：该是「$2」，是「$3」"; fi
}

work=$(mktemp -d) && work=$(cd "$work" && pwd -P) || exit 1
# 底座抄一份进临时文件夹再开：自己开的（连同它们开的）都认得出
mkdir -p "$work/bin" && cp "$base" "$work/bin/" || exit 2
for file in "$(dirname "$base")"/*.dylib "$(dirname "$base")"/*.so; do [ -f "$file" ] && cp "$file" "$work/bin/"; done
base=$work/bin/$(basename "$base")
mine() { ps -axo pid=,comm= | awk -v b="$base" '{ p = $1; sub(/^ *[0-9]+ /, "") } $0 == b { print p }'; }
finish() {
    local p
    for p in $(mine); do kill "$p" 2>/dev/null; done
    sleep 0.3
    for p in $(mine); do kill -9 "$p" 2>/dev/null; done
    rm -rf "${work:?}"
}
trap finish EXIT
trap 'exit 130' INT TERM
export KEAINIE_HOME=$work/home
stage=$work/stage make=$work/make
mkdir -p "$KEAINIE_HOME" "$stage" "$make"
[ -n "$shots" ] && mkdir -p "$shots"
cp "$here"/dotnet/*.cs "$make/"

run() { # 在 $make 里跑一个程序，标准输入照给：run <最多几秒> <程序> 参数…
    local limit=$1
    shift
    (cd "$make" && timeout "$limit" "$base" --ntdll-start "$ntdll" "$@")
}
# 给舞台一行命令，等有窗口的那个进程做完，答它的回话
stage() {
    local before
    before=$(grep -c '^\.$' "$stage/out")
    printf '%s\n' "$1" >>"$stage/in"
    for _ in $(seq 200); do
        [ "$(grep -c '^\.$' "$stage/out")" -gt "$before" ] && break
        sleep 0.05
    done
    awk -v b="$before" '/^\.$/ { c++; next } c >= b && !/^> /' "$stage/out"
}
until_seen() { # 最多 $1 秒，等 $2 那条命令的回话里出现 $3
    local end=$((SECONDS + $1))
    while [ $SECONDS -lt "$end" ] && kill -0 "$pid" 2>/dev/null; do
        tree=$(stage "$2")
        case $tree in *"$3"*) return 0 ;; esac
        sleep 0.2
    done
    return 1
}
now() { perl -MTime::HiRes=time -e 'printf "%.1f\n", time'; }
launch() { # 开一个有窗口的：launch <程序> <窗口标题>；答它开了多久
    local from
    : >"$stage/in"
    : >"$stage/out"
    from=$(now)
    (cd "$make" && KEAINIE_BASE_STAGE=$stage exec "$base" --ntdll-start "$ntdll" "$1") >"$work/said" 2>"$work/err" </dev/null &
    pid=$!
    until_seen 90 windows "$2" || return 1
    took=$(perl -e "printf '%.1f', $(now) - $from")
}
closed() { # 点标题栏上的关闭，退出码放进 code
    stage "close $(stage windows | awk '$1 == "window" && $7 == 1 { print $2; exit }')" >/dev/null
    for _ in $(seq 100); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
    kill -0 "$pid" 2>/dev/null && { code=关不掉; return; }
    wait "$pid"
    code=$?
}
middle() { printf '%s\n' "$tree" | awk -v word="$1" 'index($0, word) { print int($3 + $5 / 2), int($4 + $6 / 2); exit }'; }
picture() { # 截图：picture <存成什么>；像素用 painted 问
    rm -f "$work/shot.bmp"
    stage "shot $work/shot.bmp" >/dev/null
    [ -n "$shots" ] && sips -s format png "$work/shot.bmp" --out "$shots/$1.png" >/dev/null 2>&1
    [ -s "$work/shot.bmp" ]
}
painted() { # 屏幕上几个点该是什么颜色：painted <说法> <rrggbb…，空格隔开> <x> <y>…；半透明的四舍五入可以差 1
    local name=$1 want=$2 got
    shift 2
    # shellcheck disable=SC2086 # 几个颜色
    got=$(python3 -I - "$work/shot.bmp" $want -- "$@" <<'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
start, width, height, bits = *struct.unpack_from("<I", data, 10), *struct.unpack_from("<ii", data, 18), *struct.unpack_from("<H", data, 28)
row = (width * bits // 8 + 3) & ~3
cut = sys.argv.index("--")
want = [bytes.fromhex(c) for c in sys.argv[2:cut]]
points = [int(n) for n in sys.argv[cut + 1:]]
got = []
for x, y in zip(points[::2], points[1::2]):
    line = y if height < 0 else height - 1 - y
    got.append(data[start + line * row + x * bits // 8:][:3][::-1])
near = len(want) == len(got) and all(abs(a - b) <= 1 for w, g in zip(want, got) for a, b in zip(w, g))
print("" if near else " ".join(g.hex() for g in got) or "没有这几个点")
PY
    )
    if [ -z "$got" ]; then ok "$name"; else bad "${name}：该是 ${want}，是 $got"; fi
}

mono='C:\windows\mono\mono-2.0\lib\mono'
gac() { printf '/r:%s\\gac\\%s\\4.0.0.0__%s\\%s.dll' "$mono" "$1" "$2" "$1"; }
wpf=(
    "$(gac PresentationFramework 31bf3856ad364e35)" "$(gac PresentationCore 31bf3856ad364e35)"
    "$(gac WindowsBase 31bf3856ad364e35)" "$(gac System.Xaml b77a5c561934e089)"
)
cmd=$(dirname "$ntdll")/cmd.exe
build() { # build <源文件> <成品> <x64|x86> <exe|winexe> 参数…
    local from=$1 to=$2 platform=$3 kind=$4
    shift 4
    run 120 "$cmd" /c "$mono\\4.5\\csc.exe" /nologo /utf8output "/target:$kind" "/platform:$platform" "/out:$to" "$@" "$from" </dev/null >"$work/build" 2>&1
    [ -s "$make/$to" ] || { bad "编 ${to}：$(grep -v '^底座' "$work/build" | head -3)"; return 1; }
    ok "编 $to"
}

for bits in 64 32; do
    platform=x64
    [ $bits = 32 ] && platform=x86
    say "$bits 位"

    if build line.cs "line$bits.exe" $platform exe /r:System.Core.dll /r:System.Xml.dll /r:System.Xml.Linq.dll; then
        printf 'abc 你好\n' | run 60 "line$bits.exe" $bits '两 个字' '"引号"' '' >"$work/said" 2>"$work/err"
        code=$?
        same "命令行：退出码" 42 $code
        many=$(wc -l <"$here/dotnet/line.txt" | tr -d ' ')
        wrong=$(diff "$here/dotnet/line.txt" "$work/said")
        if [ -z "$wrong" ]; then ok "命令行：$many 件事答的都对"; else bad "命令行答的不对："; say "$wrong"; fi
    fi

    if build forms.cs "forms$bits.exe" $platform winexe /r:System.Windows.Forms.dll /r:System.Drawing.dll; then
        if launch "forms$bits.exe" "WinForms 窗口"; then
            ok "WinForms：窗口出来了（$took 秒）"
            until_seen 20 tree "] 画板" # 窗口先露面、控件后摆，它是最后一个
            read -r x y <<<"$(middle '] 加一')"
            stage "click $x $y" >/dev/null
            stage "click $x $y" >/dev/null
            if until_seen 5 tree "点了 2 下"; then ok "WinForms：点了两下，数字变了"; else bad "WinForms：点了两下，窗口里是 $tree"; fi
            read -r x y <<<"$(middle '] 勾上')"
            stage "click $x $y" >/dev/null
            read -r x y <<<"$(middle '.EDIT.')"
            stage "click $x $y" >/dev/null
            stage "say 你好 abc" >/dev/null
            sleep 0.5
            # 自己画的那块在客户区的 280,20；按钮在 20,20，照它的位置算
            read -r x y <<<"$(printf '%s\n' "$tree" | awk 'index($0, "] 加一") { print $3 + 260, $4; exit }')"
            if picture "forms$bits"; then
                painted "WinForms：自己画的四块颜色、一条斜线" "ff0000 00a050 0000ff ffffff 000000" \
                    $((x + 25)) $((y + 25)) $((x + 75)) $((y + 25)) $((x + 25)) $((y + 75)) $((x + 90)) $((y + 60)) $((x + 75)) $((y + 75))
            else
                bad "WinForms：没截到图"
            fi
            closed
            same "WinForms：点了两下、勾上、关窗口，退出码" 21 "$code"
            same "WinForms：编辑框里打得进字" "你好 abc" "$(cat "$work/said")"
        else
            bad "WinForms：90 秒没出窗口：$(tail -3 "$work/err")"
        fi
    fi

    if build wpf.cs "wpf$bits.exe" $platform winexe "${wpf[@]}"; then
        if launch "wpf$bits.exe" "WPF 窗口"; then
            for _ in $(seq 100); do grep -q '^at circle' "$work/err" && break; sleep 0.1; done
            ok "WPF：窗口出来了（$took 秒）"
            at() { awk -v name="$1" '$1 == "at" && $2 == name { print $3, $4 }' "$work/err"; }
            # shellcheck disable=SC2046 # 六个数
            if picture "wpf$bits-before"; then
                painted "WPF：三个色块，一个半透明" "ff0000 7a7afa 00a050" $(at square) $(at half) $(at circle)
            else
                bad "WPF：没截到图"
            fi
            stage "click $(at button)" >/dev/null
            sleep 0.5
            stage "click $(at button)" >/dev/null
            stage "click $(at box)" >/dev/null
            stage "say 你好 abc" >/dev/null
            if until_seen 5 windows "WPF 窗口：你好 abc"; then ok "WPF：编辑框里打得进字，绑着的标题跟着变"; else bad "WPF：打字以后窗口是 $tree"; fi
            sleep 0.5
            # shellcheck disable=SC2046 # 两个数
            if picture "wpf$bits"; then painted "WPF：点了按钮，方块换了颜色" ffa000 $(at square); else bad "WPF：没截到图"; fi
            closed
            same "WPF：关窗口，退出码" 27 "$code"
            same "WPF：编辑框里的字" "你好 abc" "$(cat "$work/said")"
        else
            bad "WPF：90 秒没出窗口：$(tail -3 "$work/err")"
        fi
    fi
done
say ".NET $good / $all"
[ "$good" = "$all" ]
