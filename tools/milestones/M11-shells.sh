#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M11 里程序坞的壳那一份（base/crates/host/src/shells.rs，ADR 0320）：壳被拖走、删掉，程序换版、改名，运行时换了、旧的没了，
# 好几个一起开，都开得了，开的都是原来那个环境里的那个程序；真开不了的说一句人话，什么也不多建。答「M11 壳 n / n」，全过答 0。
#
#   tools/milestones/M11-shells.sh <keainie 命令行> <底座的运行时文件夹> [换版以后六个一起开几回，平常 40]
#
# 开的程序（app/shell.c）是有窗口那一类的，其实一个窗口也不开，所以不抢屏幕。主文件夹、Keainie 的文件夹都是临时的，跑完就删。
set -u
[ $# -ge 2 ] || { sed -n 3,9p "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
keainie=$(cd "$(dirname "$1")" && pwd)/$(basename "$1") runtime=$(cd "$2" && pwd) || exit 2
rounds=${3:-40}
# 短一点：环境里放着套接字，路径最长 104 个字节
work=$(mktemp -d /private/tmp/keainie-shells.XXXXXX) || exit 2
export HOME=$work/home KEAINIE_HOME=$work/k KEAINIE_LANGUAGE=zh-Hans
unset KEAINIE_BASE_HEADLESS KEAINIE_BASE_HOME
prefix=$KEAINIE_HOME/envs/shells/prefix
finish() {
    KEAINIE_BASE_HOME=$prefix "$KEAINIE_HOME/runtimes/two/bin/keainie-base" --stop 2 >/dev/null 2>&1
    chmod -R u+w "$work" 2>/dev/null
    rm -rf "${work:?}"
}
trap finish EXIT
trap 'exit 143' INT TERM
good=0 all=0
check() {
    local what=$1
    shift
    all=$((all + 1))
    if "$@" >/dev/null 2>&1; then good=$((good + 1)); echo "  过  $what"; else echo "  不过  $what"; fi
}

mkdir -p "$HOME/Applications/Keainie"
for id in one two; do
    mkdir -p "$KEAINIE_HOME/runtimes/$id"
    cp -Rc "$runtime/bin" "$runtime/lib" "$runtime/share" "$KEAINIE_HOME/runtimes/$id/" || exit 2
    printf '{ "id": "%s", "kind": "base", "version": "dev", "source": "local", "sha256": "0", "entry": "bin/keainie-base" }\n' $id \
        >"$KEAINIE_HOME/runtimes/$id/keainie-runtime.json"
done
build() { # 存成什么 说明（FileDescription）
    cat >"$work/v.rc" <<RC
1 VERSIONINFO
FILEVERSION 1,0,0,0
BEGIN
  BLOCK "StringFileInfo" BEGIN BLOCK "040904B0" BEGIN VALUE "FileDescription", "$2\\0" END END
  BLOCK "VarFileInfo" BEGIN VALUE "Translation", 0x409, 1200 END
END
RC
    x86_64-w64-mingw32-windres "$work/v.rc" "$work/v.o" &&
        x86_64-w64-mingw32-gcc -mwindows -Os -s -static -o "$1" "$here/app/shell.c" "$work/v.o" || exit 2
}
"$keainie" env create shells --runtime one >"$work/log" 2>&1 || { cat "$work/log"; exit 2; }
drive=$prefix/drive_c
build "$work/a.exe" "Nice Tool" && build "$work/b.exe" "Nice tool"
mkdir -p "$drive/nice" && cp "$work/a.exe" "$drive/nice/nice.exe" && cp "$work/a.exe" "$drive/other.exe"

open() { "$keainie" run shells 'C:\nice\nice.exe' >"$work/log" 2>&1; }
spawn() { # 当子进程一起开几个：答开成了几个
    rm -f "$drive/codes.txt"
    "$keainie" run shells 'C:\other.exe' "$1" 'C:\nice\nice.exe' >"$work/log" 2>&1
    grep -c '^exit 0$' "$drive/codes.txt"
}
lines() { grep -c '^C:\\nice$' "$drive/opened.txt" 2>/dev/null; }
opened() { [ "$(lines)" -eq $(($1 + 1)) ]; } # 比上回多了一行，从程序的文件夹开始的
"$keainie" run shells 'C:\other.exe' >"$work/log" 2>&1
other=$(basename "$(dirname "$(find "$prefix/dock-1" -maxdepth 2 -name '*.app')")")
bundle() { find "$prefix/dock-1" -maxdepth 2 -iname 'nice tool.app' | grep -v "$other"; }
shell() { find "$1/Contents/MacOS" -type f; }
click() { (cd / && "$(shell "$1")") >"$work/log" 2>&1; } # 像程序坞那样开：没有参数，当前文件夹是 /
around() { find "$work" -maxdepth 4 -not -path "$KEAINIE_HOME*" -not -name '*.txt' -not -name log | sort; }

open
check "开一回就有壳，名字是程序说的" [ "$(basename "$(bundle)")" = "Nice Tool.app" ]
n=$(lines)
click "$(bundle)"
check "不带参数点开壳：开的是它，从它的文件夹开始" opened "$n"
rm -rf "$(bundle)"
check "壳删掉了：当子进程照样开得了" [ "$(spawn 1)" = 1 ]
check "壳又有了" test -n "$(bundle)"

# 建好图标的时候先备好（--shell）：壳有了，程序没开；命令行的程序没有壳
rm -rf "$(bundle)"
n=$(lines)
KEAINIE_BASE_HOME=$prefix "$KEAINIE_HOME/runtimes/one/bin/keainie-base" --shell "$drive/nice/nice.exe" >"$work/log" 2>&1
check "先备好：答成了，壳有了" test $? = 0 -a -n "$(bundle)"
check "先备好：程序没开" [ "$(lines)" = "$n" ]

# 换进壳里过一回的（记着自己的进程号，exec 不变）不再换：壳再怎么不对，也不会没完没了地重开自己。别人的进程号不算
moved() { # 记着的进程号
    (cd "$drive/nice" && KEAINIE_BASE_HOME=$prefix bash -c 'KEAINIE_BASE_MOVED='"$1"' exec "$0" "$@"' \
        "$KEAINIE_HOME/runtimes/one/bin/keainie-base" --ntdll-start \
        "$KEAINIE_HOME/runtimes/one/lib/wine/x86_64-windows/ntdll.dll" "$drive/nice/nice.exe") >"$work/log" 2>&1
}
rm -rf "$(bundle)"
n=$(lines)
moved '$$'
check "换过一回的：不再换，程序照开" test -z "$(bundle)" -a "$(lines)" -eq $((n + 1))
moved 1
check "记着的是别人：照样换进壳里" test -n "$(bundle)" -a "$(lines)" -eq $((n + 2))

# 从程序坞「在访达中显示」拖去「应用程序」
away="$HOME/Applications/Keainie/Nice Tool.app"
mv "$(bundle)" "$away"
around >"$work/before.txt"
n=$(lines)
click "$away"
check "壳拖走了：点它，开的还是原来那个环境里的" opened "$n"
around >"$work/after.txt"
check "拖去的地方往上几层什么也没多" cmp "$work/before.txt" "$work/after.txt"
check "壳拖走了：当子进程照样开得了" [ "$(spawn 1)" = 1 ]
rm -rf "$(bundle)"
open
check "壳没了：从图标照样开得了，又有了壳" test -n "$(bundle)"

# 更新：说明只差大小写
cp "$work/b.exe" "$drive/nice/nice.exe"
check "换了只差大小写的说明：当子进程开得了" [ "$(spawn 1)" = 1 ]
check "壳的名字跟着变" [ "$(basename "$(bundle)")" = "Nice tool.app" ]

# 壳在、可是系统不让它跑：退回底座自己的可执行文件，程序照样开
file=$(shell "$(bundle)")
chmod 0 "$file"
check "壳没有执行的权限：当子进程照样开得了" [ "$(spawn 1)" = 1 ]
chmod 755 "$file"
cp "$file" "$work/good" && rm "$file" && head -c 100000 "$work/good" >"$file" && chmod 755 "$file"
check "壳只剩半截：当子进程照样开得了" [ "$(spawn 1)" = 1 ]
# 从图标、从 Keainie 开的也一样，坏了的那个跟着重摆好
from_keainie() { local n; n=$(lines); open && opened "$n"; }
runtime_is() { [ "$(readlink "$prefix/dock-1/runtime")" = "$KEAINIE_HOME/runtimes/$1/bin" ]; }
whole() { file=$(shell "$(bundle)"); cmp "$file" "$KEAINIE_HOME/runtimes/one/bin/keainie-base" && [ -x "$file" ]; }
file=$(shell "$(bundle)") && chmod 755 "$file"
check "只剩半截的，下一回就重摆好了" whole
chmod 0 "$file"
check "壳没有执行的权限：从图标照样开得了" from_keainie
check "那个壳也好了" whole
rm "$file" && head -c 100000 "$work/good" >"$file" && chmod 755 "$file"
check "壳只剩半截：从图标照样开得了" from_keainie
check "那个壳也好了" whole
# 换新的换到一半被杀了：壳是新的，记着的还是旧的（以前在壳里没完没了地重开自己）
says_version() { readlink "$(bundle)/Contents/Resources/version"; }
made=$(says_version)
ln -sfn 0123456789abcdef "$(bundle)/Contents/Resources/version"
check "壳说自己是别的版本：从图标照样开得了" from_keainie
check "那个壳也对上了" [ "$(says_version)" = "$made" ]
rm "$(bundle)/Contents/Resources/home"
n=$(lines)
(cd "$drive/nice" && KEAINIE_BASE_HOME=$prefix "$(shell "$(bundle)")" --ntdll-start \
    "$KEAINIE_HOME/runtimes/one/lib/wine/x86_64-windows/ntdll.dll" "$drive/nice/nice.exe") >"$work/log" 2>&1
check "壳说不出是哪个环境的：开得了" opened "$n"
check "环境用的还是那个运行时" runtime_is one
check "从图标也开得了" from_keainie

# 连着换版，六个一起开：当子进程开的，从头开的
version() { cp "$work/$([ $(($1 % 2)) = 0 ] && echo b || echo a).exe" "$drive/nice/nice.exe"; }
sum=0
for i in $(seq "$rounds"); do
    version "$i"
    sum=$((sum + $(spawn 6)))
done
check "连着换版，每回一起开六个子进程：开成 $sum / $((rounds * 6))" [ "$sum" = $((rounds * 6)) ]
sum=0
for i in $(seq "$rounds"); do
    version "$i"
    pids=()
    for _ in 1 2 3 4 5 6; do
        (cd "$drive/nice" && KEAINIE_BASE_HOME=$prefix exec "$KEAINIE_HOME/runtimes/one/bin/keainie-base" --ntdll-start \
            "$KEAINIE_HOME/runtimes/one/lib/wine/x86_64-windows/ntdll.dll" "$drive/nice/nice.exe") >/dev/null 2>&1 &
        pids+=($!)
    done
    for pid in "${pids[@]}"; do wait "$pid" && sum=$((sum + 1)); done
done
check "连着换版，每回一起从头开六个：开成 $sum / $((rounds * 6))" [ "$sum" = $((rounds * 6)) ]
check "一个程序还是一个壳" [ "$(bundle | wc -l)" -eq 1 ]

# 换运行时，旧的删掉
"$keainie" env set shells --runtime two >"$work/log" 2>&1 || cat "$work/log"
mv "$KEAINIE_HOME/runtimes/one" "$work/gone"
n=$(lines)
click "$(bundle)"
check "换了运行时、旧的没了：点程序坞里留着的照样开" opened "$n"
n=$(lines)
click "$away"
check "拖走的那个也开得了" opened "$n"

# 真开不了的：说得出一句话，什么都不建（不开窗口的跑法只写到终端，不弹框）
says() {
    KEAINIE_BASE_HEADLESS=1 click "$1"
    [ $? = 126 ] && grep -qE "$2" "$work/log"
}
again='Open it from Keainie once|请到 Keainie 里再打开一次' gone='no longer there|已经不在了'
mv "$KEAINIE_HOME/runtimes/two" "$work/gone2"
check "运行时没了：请用户到 Keainie 里再开一次" says "$away" "$again"
mv "$work/gone2" "$KEAINIE_HOME/runtimes/two"
mv "$drive/nice" "$work/nice"
check "程序卸掉了：说它不在了" says "$away" "$gone"
mv "$work/nice" "$drive/nice"
mv "$KEAINIE_HOME/envs/shells" "$KEAINIE_HOME/envs/moved"
check "环境没了：说它不在了" says "$away" "$gone"
check "一个文件夹也没多建" [ -z "$(find "$HOME" -name drive_c)" ]
mv "$KEAINIE_HOME/envs/moved" "$KEAINIE_HOME/envs/shells"

# 备过的头一回开不用等：系统头一回从一个地方跑可执行文件要多花两百多毫秒，备的时候已经跑过了。备过的、没备过的各五个，轮着开
two=$KEAINIE_HOME/runtimes/two
for i in 0 1 2 3 4 5 6 7 8 9; do mkdir "$drive/p$i" && cp "$work/a.exe" "$drive/p$i/p.exe"; done
KEAINIE_BASE_HOME=$prefix "$two/bin/keainie-base" --shell "$drive"/p[0-4]/p.exe >"$work/log" 2>&1
took=$(KEAINIE_BASE_HOME=$prefix python3 -I - "$two" "$drive" <<'PY'
import statistics, subprocess, sys, time
runtime, drive = sys.argv[1:]
took = {True: [], False: []}
for i in range(5):
    for ready in (True, False):
        folder = f"{drive}/p{i if ready else i + 5}"
        start = time.perf_counter()
        command = [runtime + "/bin/keainie-base", "--ntdll-start", runtime + "/lib/wine/x86_64-windows/ntdll.dll", folder + "/p.exe"]
        subprocess.run(command, cwd=folder, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
        took[ready].append((time.perf_counter() - start) * 1000)
print(*(round(statistics.median(took[ready])) for ready in (True, False)))
PY
)
check "备过的头一回开 ${took% *} 毫秒，没备过的 ${took#* }" [ $((${took% *} + 100)) -lt "${took#* }" ]
echo "M11 壳 $good / $all"
[ "$good" = "$all" ]
