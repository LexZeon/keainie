#!/bin/bash
# SPDX-License-Identifier: MIT
# M12 的一款软件：run-one.sh <名> <keainie> <运行时（已去掉出声的库）> <下载夹> <出夹>。最后一行是「过 名…」或「不过 名…」。
# apps/<名>.sh 给：SEC（时限，秒），app_drive（下载、解开、开、点），app_check（核对成品）。
set -u
NAME=$1 KEAINIE=$2 RT=$3 DL=$4 OUT=$5
APPS=$(cd "$(dirname "$0")" && pwd)
STEP=准备
SEC=600
work=$(mktemp -d /private/tmp/m12a.XXXXXX) || exit 2
export HOME=$work/h KEAINIE_HOME=$work/k KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_LANGUAGE=zh-Hans
STAGE=$work/stage
export KEAINIE_BASE_STAGE=$STAGE
mkdir -p "$HOME/Documents" "$STAGE" "$KEAINIE_HOME/runtimes/keainie-base-m12"
: >"$STAGE/in"
: >"$STAGE/out"
P='' C='' A='' W='' MAIN='' FOLDER=''

stop_env() {
    [ -z "$P" ] || KEAINIE_BASE_HOME=$P "$KEAINIE_HOME/runtimes/keainie-base-m12/bin/keainie-base" --stop 3 >/dev/null 2>&1
}
finish() { # 过|不过 说明
    [ "$1" = 过 ] || { [ -z "$P" ] || shot fail >/dev/null 2>&1; }
    stop_env
    [ "$1" = 过 ] || [ -z "$C" ] || { echo "-- 工作夹和新出的文件"; ls -l "$W"; find "$C/users" -type f \( -name 'out*' -o -name '*.svg' \) 2>/dev/null | head -n 5; }
    cat "$KEAINIE_HOME"/logs/*.log >"$OUT/program.log" 2>/dev/null
    grep -a '底座还没做\|出错\|断点\|[Uu]nimplemented' "$OUT/program.log" 2>/dev/null | cut -c1-200 | sort | uniq -c | sort -rn | head -20
    cd /
    chmod -R u+w "${work:?}" 2>/dev/null
    # 留着解开的软件（M12_KEEP=文件夹）：接着从 Keainie.app 里开真窗口（M11-app.sh 的 M11_BIG），它要的那个 exe 写在名单里
    if [ "$1" = 过 ] && [ -n "${M12_KEEP:-}" ] && [ -n "$MAIN" ]; then
        rm -rf -- "${M12_KEEP:?}/$NAME"
        mkdir -p "$M12_KEEP" && mv "$FOLDER" "$M12_KEEP/$NAME" && echo "$M12_KEEP/$NAME/${MAIN#"$FOLDER/"}" >>"$M12_KEEP/list"
    fi
    rm -rf -- "${work:?}"
    echo "$1 ${NAME}：${2}（$((SECONDS)) 秒）"
    exit 0
}
die() { finish 不过 "停在「${STEP}」：$1"; }
pass() { finish 过 "$1"; }
step() {
    STEP=$1
    echo "== ${1}（$SECONDS 秒）"
    [ "$SECONDS" -lt "$SEC" ] || die "超过时限 $SEC 秒"
}

# 下载（下载夹里有、摘要对得上的不再下）：get 文件名 网址 256:…|512:…|none
get() {
    local f=$DL/$1 algo=${3%%:*} sum=${3#*:}
    step "下载 $1"
    if [ "$3" != none ] && [ -f "$f" ] && [ "$(shasum -a "$algo" "$f" | cut -d' ' -f1)" = "$sum" ]; then return 0; fi
    curl -sSfL -m 900 -o "$f.part" "$2" || die 下载失败
    mv "$f.part" "$f"
    if [ "$3" = none ]; then
        echo "官方没公布摘要；这次下到的 sha256 $(shasum -a 256 "$f" | cut -d' ' -f1)"
    elif [ "$(shasum -a "$algo" "$f" | cut -d' ' -f1)" != "$sum" ]; then
        rm -f "$f"
        die 摘要对不上
    fi
}
z7() { # 解到哪 包
    get 7z2606-mac.tar.xz https://github.com/ip7z/7zip/releases/download/26.06/7z2606-mac.tar.xz \
        256:b6f17920b4240940461dac8ef4009891881ac44d2a5ead625ede2ec8472185dd
    [ -x "$work/7zz/7zz" ] || { mkdir -p "$work/7zz" && tar -xf "$DL/7z2606-mac.tar.xz" -C "$work/7zz"; } || die "7zz 解不开"
    "$work/7zz/7zz" x -y -o"$1" "$2" >/dev/null || die "解不开 ${2##*/}"
}
unz() { mkdir -p "$1" && unzip -q -o "$2" -d "$1" || die "解不开 ${2##*/}"; }

# 建环境：照 App 的路
env_up() {
    local r=$KEAINIE_HOME/runtimes/keainie-base-m12
    step 建环境
    cp -Rc "$RT/bin" "$RT/lib" "$RT/share" "$r/" || die 抄运行时
    printf '{ "id": "keainie-base-m12", "kind": "base", "version": "dev", "source": "local", "sha256": "0", "entry": "bin/keainie-base" }\n' \
        >"$r/keainie-runtime.json"
    { "$KEAINIE" runtime use keainie-base-m12 && "$KEAINIE" env create m12; } >"$work/env.log" 2>&1 ||
        { cat "$work/env.log"; die 建环境失败; }
    P=$KEAINIE_HOME/envs/m12/prefix
    C=$P/drive_c
    A=$C/app
    W=$C/w
    mkdir -p "$A" "$W"
}
# Mac 路径（drive_c 里的）换成 Windows 路径
win() { local p=${1#"$C"}; echo "C:${p//\//\\}"; }

# 开一个程序（放后台）：start 程序的 Mac 路径 参数…
start() {
    local exe=$1
    shift
    step "开 ${exe##*/}"
    # 解包的整个留；装进 C 盘的留它自己那个文件夹（exe 在 bin、program 里的往上一层）；系统带的（记事本）不算
    case $exe in
        "$A"/*) MAIN=$exe FOLDER=$A ;;
        "$C"/windows/*) ;;
        *) MAIN=$exe FOLDER=${exe%/*} && case ${FOLDER##*/} in bin | program) FOLDER=${FOLDER%/*} ;; esac ;;
    esac
    "$KEAINIE" run m12 "$(win "$exe")" -- "$@" >>"$work/out" 2>&1 </dev/null &
}
# 命令行程序：cli 秒 程序 参数…。run 一启动就回来、不等程序，所以套一个批处理：输出进 $W/run.txt，退出码进 $W/code.txt
cli() {
    local t=$1 exe=$2 i=0 code arg line
    shift 2
    echo "-- ${exe##*/} $*"
    line="\"$(win "$exe")\""
    for arg in "$@"; do line="$line \"${arg//%/%%}\""; done
    rm -f "$W/code.txt" "$W/run.txt"
    printf '@echo off\r\n%s > C:\\w\\run.txt 2>&1\r\necho %%ERRORLEVEL%%> C:\\w\\code.txt\r\n' "$line" >"$W/cli.bat"
    "$KEAINIE" run m12 'C:\windows\system32\cmd.exe' -- /c 'C:\w\cli.bat' >>"$work/out" 2>&1 </dev/null &
    while [ ! -s "$W/code.txt" ]; do
        [ "$i" -lt "$((t * 2))" ] && [ "$SECONDS" -lt "$SEC" ] || { echo "超过 $t 秒"; return 124; }
        sleep 0.5
        i=$((i + 1))
    done
    code=$(tr -dc 0-9 <"$W/code.txt")
    cp "$W/run.txt" "$work/run"
    head -c 2000 "$work/run"
    echo
    echo "-- 退出 $code"
    return "$code"
}

# 往台子送一条命令，等它回完；回的东西打出来
st() {
    local from i=0
    from=$(wc -l <"$STAGE/out")
    printf '%s\n' "$*" >>"$STAGE/in"
    while ! tail -n +"$((from + 1))" "$STAGE/out" | grep -qx '\.'; do
        sleep 0.2
        i=$((i + 1))
        [ "$i" -lt 300 ] || return 1
    done
    tail -n +"$((from + 1))" "$STAGE/out" | grep -v '^[>.]'
    return 0
}
do_() { local c; for c in "$@"; do st "$c" >/dev/null || die "台子没回话（${c}）"; sleep 0.3; done; }
shot() {
    st "shot $STAGE/$1.bmp" >/dev/null || return 1
    sleep 0.5
    local b
    for b in "$STAGE/$1.bmp" "$STAGE/$1.bmp".*.bmp; do
        [ -f "$b" ] && sips -s format png "$b" --out "$OUT/$1.png" >/dev/null 2>&1
        rm -f "$b"
    done
    [ -f "$OUT/$1.png" ]
}
# 等一扇看得见、标题或类名对得上的窗口：waitwin 秒 正则 [最小宽]。WX WY WW WH 是它的位置大小
waitwin() {
    local line end=$((SECONDS + $1))
    while :; do
        line=$(st windows | grep -a -E "$2" | awk -v w="${3:-100}" '$7==1 && $5>=w' | head -n 1)
        [ -n "$line" ] && break
        # 按过了多少秒算：程序退了台子不回话，一问就要等一分钟
        [ "$SECONDS" -lt "$end" ] && [ "$SECONDS" -lt "$SEC" ] || die "等不到窗口 $2"
        sleep 1
    done
    # shellcheck disable=SC2034
    read -r _ _ WX WY WW WH _ <<<"$line"
}
# 点标题正好是这个的控件（tree 里找）：ctl 正则；找不到答 1
ctl() {
    local line x y w h
    line=$(st tree | grep -a -E "$1" | awk '$5>0 && $6>0' | head -n 1)
    [ -n "$line" ] || return 1
    read -r _ _ x y w h _ <<<"$line"
    do_ "click $((x + w / 2)) $((y + h / 2))"
}
# 点某个窗口里相对左上角的一处：窗口挪了地方也点得准（先 waitwin）
at() { do_ "click $((WX + $1)) $((WY + $2))"; }
key() { do_ "key $1"; }
chord() { do_ "key $1 down" "key $2" "key $1 up"; } # chord 11 53 = Ctrl+S
type_() { do_ "text $1"; }
# 画一笔：drag x y x y …
drag() {
    do_ "move $1 $2" "left down $1 $2"
    while [ $# -gt 2 ]; do shift 2; do_ "move $1 $2"; done
    do_ "left up $1 $2"
}
waitfile() { # 秒 文件 [最少字节]
    local i=0 last=-1 size
    while :; do
        size=$(stat -f %z "$2" 2>/dev/null || echo 0)
        [ "$size" -ge "${3:-1}" ] && [ "$size" = "$last" ] && break
        last=$size
        i=$((i + 1))
        [ "$i" -lt "$1" ] && [ "$SECONDS" -lt "$SEC" ] || die "等不到成品 ${2##*/}"
        sleep 1
    done
    cp "$2" "$OUT/"
}
# 图里合条件的像素数：pixels 图 'r<80 and g<80 and b<80' [x0 y0 x1 y1]
pixels() {
    sips -s format bmp "$1" --out "$work/px.bmp" >/dev/null 2>&1 || { echo 0; return; }
    python3 -I - "$work/px.bmp" "$2" "${@:3}" <<'PY'
import struct, sys
d = open(sys.argv[1], 'rb').read()
off, = struct.unpack_from('<I', d, 10)
w, h = struct.unpack_from('<ii', d, 18)
bpp, = struct.unpack_from('<H', d, 28)
n, step = bpp // 8, (w * bpp // 8 + 3) // 4 * 4
box = [int(v) for v in sys.argv[3:7]] or [0, 0, w, abs(h)]
test = compile(sys.argv[2], 'test', 'eval')
count = 0
for y in range(box[1], min(box[3], abs(h))):
    row = off + (abs(h) - 1 - y if h > 0 else y) * step
    for x in range(box[0], min(box[2], w)):
        b, g, r = d[row + x * n:row + x * n + 3]
        count += bool(eval(test, {'r': r, 'g': g, 'b': b}))
print(count)
PY
}
pngsize() { sips -g pixelWidth -g pixelHeight "$1" 2>/dev/null | awk '/pixel/{printf "%s%s", s, $2; s="x"}'; }

# 音视频成品的时长（秒，取整），打不开答 0
duration() {
    local d
    d=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$1" 2>/dev/null)
    echo "${d%%.*}" | grep -x '[0-9]*' || echo 0
}
# make_avi 文件 [每秒几帧]：一段 100 帧（缺省 4 秒）、纯橙色的无压缩 AVI（放片子、转码用）
make_avi() {
    python3 -I - "$1" "${2:-25}" <<'PY'
import struct, sys
w, h, n, fps = 320, 240, 100, int(sys.argv[2])
def ch(t, d): return t + struct.pack('<I', len(d)) + d + (b'\0' if len(d) & 1 else b'')
def lst(t, d): return ch(b'LIST', t + d)
size = w * h * 3
avih = struct.pack('<14I', 1000000 // fps, size * fps, 0, 0x10, n, 0, 1, size, w, h, 0, 0, 0, 0)
strh = b'vidsDIB ' + struct.pack('<IHHIIIIIIiI4h', 0, 0, 0, 0, 1, fps, 0, n, size, -1, 0, 0, 0, w, h)
strf = struct.pack('<IiiHHIIiiII', 40, w, h, 1, 24, 0, size, 0, 0, 0, 0)
movi, idx, off = b'', b'', 4
for i in range(n):
    c = ch(b'00db', bytes([20, 120, 240]) * (w * h))
    idx += b'00db' + struct.pack('<III', 0x10, off, size)
    off += len(c)
    movi += c
body = b'AVI ' + lst(b'hdrl', ch(b'avih', avih) + lst(b'strl', ch(b'strh', strh) + ch(b'strf', strf))) + lst(b'movi', movi) + ch(b'idx1', idx)
open(sys.argv[1], 'wb').write(ch(b'RIFF', body))
PY
}
# shellcheck disable=SC2034
orange='r>200 and 80<g<170 and b<70'

trap 'die 被打断' INT TERM
# shellcheck disable=SC1090
. "$APPS/$NAME.sh"
app_drive
app_check
die "核对脚本没下结论"
