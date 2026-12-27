#!/bin/bash
# SPDX-License-Identifier: MIT
# 照 M12-apps.sh 和 apps/run-one.sh，每款一个家，只看开没开起来。清单见 opens.tsv。
# tools/milestones/opens.sh <底座运行时夹> <下载夹> <出夹> [名…]
set -u
usage() { echo "用法：$0 <底座运行时夹> <下载夹> <出夹> [名…]" >&2; exit 2; }
[ $# -ge 3 ] || usage
here=$(cd "$(dirname "$0")" && pwd) || exit 2
rt=$(cd "$1" && pwd) || exit 2
[ -x "$rt/bin/keainie-base" ] && [ -f "$rt/lib/wine/x86_64-windows/ntdll.dll" ] || usage
mkdir -p "$2" "$3" || exit 2
dl=$(cd "$2" && pwd) || exit 2
out=$(cd "$3" && mktemp -d "$PWD/opens.XXXXXX") || exit 2
shift 3
jobs=${OPENS_JOBS:-2}
seconds=${OPENS_SECONDS:-45}
for num in "$jobs" "$seconds"; do
    [[ $num =~ ^[1-9][0-9]*$ ]] || usage
done
echo "记录在 $out"
python3 -I "$here/opens.py" select "$here/opens.tsv" "$@" >"$out/list.tsv" || exit 2

# 舞台的 shot 按空白断词。临时文件夹用短路径，底座进程之间的套接字也放得下。
tmp=$(mktemp -d "${TMPDIR:-/private/tmp}/op.XXXXXX") || exit 2
trap 'rm -rf -- "${tmp:?}"' EXIT
[[ $tmp = /* && $tmp != *[[:space:]]* ]] || { echo "请把 TMPDIR 设为不带空格的绝对路径"; exit 2; }
export TMPDIR=$tmp KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_SHOW_ON KEAINIE_BASE_STAGE
# 和 M12 一样，去掉声音驱动。给的运行时已经去掉了就直接用。
audio=lib/wine/x86_64-unix/winecoreaudio.so
if [ -e "$rt/$audio" ]; then
    cp -Rc "$rt" "$tmp/rt" && chmod u+w "$tmp/rt/${audio%/*}" && rm -f "$tmp/rt/$audio" || exit 2
    rt=$tmp/rt
fi
export KEAINIE_BASE_RT=$rt
base=$rt/bin/keainie-base
ntdll=$rt/lib/wine/x86_64-windows/ntdll.dll

# M9、M11 用的公开 Vision 接口。只有「字」要编认字的小工具。
if awk -F '\t' '$3!="" && $6~/^字=/{yes=1} END{exit !yes}' "$out/list.tsv"; then
    OPENS_HERE=$here nice make -B -s -j 4 -f - <<'MAKE' || exit 2
screen:
	clang -O2 -fobjc-arc -o "$$TMPDIR/screen" "$$OPENS_HERE/screen.m" -framework Foundation -framework Vision -framework CoreGraphics -framework ImageIO
MAKE
fi

# 下载夹只留完整的包。摘要没钉住时到这里就停，连解包也不做。
fetch() {
    local url=$1 sha=$2 dest=$3 got
    if [ ! -f "$dest" ]; then
        if ! curl -q -fsSL --proto '=https' -m 600 --max-filesize 300000000 -o "$work/part" "$url" ||
            ! mv "$work/part" "$dest"; then
            echo "下载失败 $url"; return 2
        fi
    fi
    got=$(shasum -a 256 <"$dest") || { echo "读不了 $dest"; return 2; }
    got=${got%% *}
    [ -n "$sha" ] || { echo "待核对 sha256 $got"; return 2; }
    [ "$sha" = "$got" ] || { echo "摘要不对，实收 $got"; return 2; }
}

unpack() {
    local file=$1
    case $file in
        *.zip) tar -xf "$file" -C "$app" ;;
        *.7z|*.exe)
            if [[ $file = *.exe && ${file##*/} = "$exe" ]]; then
                cp "$file" "$app/"
                return
            fi
            # 和 M12 的 z7 一样，解 7z 和自解压包，不跑安装程序
            local pack=7z2606-mac.tar.xz
            fetch "https://github.com/ip7z/7zip/releases/download/26.06/$pack" \
                b6f17920b4240940461dac8ef4009891881ac44d2a5ead625ede2ec8472185dd "$dl/$pack" || return 2
            tar -xf "$dl/$pack" -C "$work" &&
                "$work/7zz" x -y -o"$app" "$file" >"$log/unpack" </dev/null ;;
        *) return 1 ;;
    esac || return
    # 有的 Windows 打包工具拿反斜杠分文件夹，Mac 上解出来成了名字里带反斜杠的一个文件；Windows 上解出来是文件夹
    local odd
    find "$app" -name '*\\*' -type f -print0 | while IFS= read -r -d '' odd; do
        local to=${odd//\\//}
        case /$to/ in */../*) return 1 ;; esac
        mkdir -p "${to%/*}" && mv -n "$odd" "$to" || return 1
    done
}

# ADR 0320：--stop 带秒数才有时限。只管这次新建的家，另外只收自己记下的 $!。
stop() {
    local failed=0
    "$base" --stop 3 >"$log/stop" 2>&1 || failed=1
    if [ -n "$pid" ]; then
        if kill -0 "$pid" 2>/dev/null; then
            kill -KILL "$pid" || failed=1
        fi
        wait "$pid" 2>/dev/null
        pid=''
    fi
    "$base" --wait 2 && "$base" --list >"$log/left" && [ ! -s "$log/left" ] || failed=1
    # run.rs 里 peer::serve 失败时，--list 是空的也不能证明子进程都走了。
    if [ "$failed" != 0 ]; then
        echo "停止或核验失败" >"$log/cleanup"
    elif grep -aq '往这个进程放不了句柄' "$log/err.txt"; then
        echo "进程通信不可用，无法核验清理" >"$log/cleanup"
    fi
    started=
}

cleanup() {
    trap '' INT TERM HUP
    [ -z "$started" ] || stop
    chmod -R u+w "${work:?}" 2>/dev/null
    rm -rf -- "${work:?}"
}

# base/crates/host/src/calls/stage.rs 和 stage/lead.rs：带头的进程先记下 done 再做一行，
# 下一行 wait 开始时，父子进程都答完上一行了。只拿到点时新问的 tree，开头的闪屏不算。
snapshot() {
    local i
    printf 'tree\nshot %s/last.bmp\ntray\nwait 0\n' "$work" >>"$stage/in"
    for ((i=0; i<50; i++)); do
        if cmp -s "$stage/in" "$stage/done"; then
            sed -n '/^> tree$/,$p' "$stage/out" >"$log/final"
            return 0
        fi
        sleep 0.1
    done
    return 1
}

seen_window() {
    # 前两轮的记录里有 0×0 的占位窗口和 16×16 的事件接收窗口。
    awk '/^window / && $7==1 && $5>32 && $6>32 {seen=1} END{exit !seen}' "$1"
}

# 先等启动器。正常退出后用 --list 看这个家，子进程接着用同一份舞台。
observe() {
    local begin=$SECONDS code=0
    while :; do
        if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
            wait "$pid"; code=$?
            pid=''
            echo "$code" >"$log/exit"
            [ "$code" = 0 ] || { echo "退出 $code"; return; }
        fi
        if [ -z "$pid" ]; then
            "$base" --list >"$log/running" || { echo "查不到进程"; return; }
            if [ ! -s "$log/running" ]; then
                if [[ $want != 输出=* ]]; then echo "提前退出"
                elif grep -aFq -- "${want#*=}" "$log/run.txt"; then echo 过
                else echo "输出不符"; fi
                return
            fi
        fi
        if [[ $want != 输出=* && ! -f $log/seconds ]]; then
            if seen_window "$stage/out"; then
                echo "$((SECONDS - begin))" >"$log/seconds"
            else
                echo windows >>"$stage/in"
            fi
        fi
        [ "$((SECONDS - begin))" -lt "$seconds" ] || break
        sleep 1
    done
    if [[ $want = 输出=* ]]; then echo "超时"
    elif ! snapshot; then echo "舞台超时"
    else
        if [ ! -f "$log/seconds" ] && seen_window "$log/final"; then
            echo "$((SECONDS - begin))" >"$log/seconds"
        fi
        echo "看图"
    fi
}

one() {
    local name=$1 url=$2 sha=$3 exe=$4 args=$5 want=$6 more
    log=$out/$name
    mkdir "$log" || exit 2
    work=$tmp/$7
    mkdir "$work" || exit 2
    pid='' started=''
    trap cleanup EXIT
    trap 'exit 1' INT TERM HUP
    app=$work/app stage=$work/stage
    export HOME=$work/h KEAINIE_HOME=$work/k KEAINIE_BASE_HOME=$work/k/base
    mkdir -p "$app" "$HOME/Documents" "$KEAINIE_BASE_HOME" "$stage" || exit 2
    local file=$dl/${url##*/} x
    fetch "$url" "$sha" "$file" >"$log/download" || exit 2
    unpack "$file" >>"$log/download" || { echo "解不开" >"$log/status"; exit 1; }
    x=$app/$exe
    if [[ ! -f $x && $exe != */* ]]; then
        # 有的压缩包顶层带版本号。只写文件名时只认唯一的那个。
        find "$app" -type f -iname "$exe" >"$work/matches"
        [ "$(wc -l <"$work/matches")" -eq 1 ] && IFS= read -r x <"$work/matches"
    fi
    if [ ! -f "$x" ] || [ -L "$x" ]; then echo "找不到唯一的 $exe" >"$log/status"; exit 1; fi
    : >"$stage/in"; : >"$stage/out"
    [[ $want = 输出=* ]] || export KEAINIE_BASE_STAGE=$stage
    read -r -a more <<<"$args"
    cd "${x%/*}" || exit 1
    "$base" --ntdll-start "$ntdll" "./${x##*/}" ${more[@]+"${more[@]}"} >"$log/run.txt" 2>"$log/err.txt" </dev/null &
    pid=$! started=yes
    observe >"$log/status"
    stop 2>>"$log/stop-errors"
    cd "$log" || exit 1
    cp "$stage/out" "$log/stage"
    if grep -qx 看图 "$log/status"; then
        python3 -I "$here/opens.py" judge "$log" "$work" "$want" >"$log/status" || echo "看图失败" >"$log/status"
    fi
    exit 0
}

# bash 3.2 没有 wait -n。分批等，打断时先让每款收自己的家。
workers=()
index=0
interrupt() {
    trap '' INT TERM HUP
    for p in ${workers[@]+"${workers[@]}"}; do kill -TERM "$p" 2>/dev/null; done
    wait
    exit 1
}
trap interrupt INT TERM HUP
# tab 属于 IFS 里的空白，直接 read 会吃掉空摘要和空参数。
while IFS=$'\034' read -r name url sha exe args want _; do
    index=$((index + 1))
    one "$name" "$url" "$sha" "$exe" "$args" "$want" "$index" &
    workers+=("$!")
    if [ "${#workers[@]}" -ge "$jobs" ]; then wait; workers=(); fi
done < <(tr '\t' '\034' <"$out/list.tsv")
wait
python3 -I "$here/opens.py" report "$out"
