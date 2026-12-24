#!/bin/bash
# SPDX-License-Identifier: MIT
# Mac 的程序来读 Windows 程序放的剪贴板（clipmac.c），打出的和 clipmac/expected.tsv 逐行比。期望的照真 Windows 2025：
# - bad：同样的字节放 CF_TEXT、照 CF_LOCALE 取 CF_UNICODETEXT 是哪些字；
# - slow：主人做一份要 5 秒的，头一次读就拿到（真 Windows 等到 30 秒）；
# - busy：主人连信都不取的，别的几种马上算没给；忙完了再读，收到一次 WM_RENDERFORMAT、拿到；own：主人忙完了自己来要，拿得到；
# - quit：在 Mac 上按 Cmd-Q（台子的 quit）：主窗口关了才毁的主人照样收 WM_RENDERALLFORMATS，它给的字留得下来（和点叉关的一样）。
# 不开窗口，剪贴板用自己的一块，不动用户的。约 45 秒。
# 用法：tools/nt-answers/clipmac.sh <keainie-base> <运行时的 ntdll.dll> <工作文件夹>
set -euo pipefail
if [ $# -ne 3 ]; then
    echo "用法：$0 <keainie-base> <ntdll.dll> <工作文件夹>" >&2
    exit 2
fi
base=$1 ntdll=$2 work=$3
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$work/home" "$work/stage"
work=$(cd "$work" && pwd)
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -o "$work/clipmac.exe" "$here/clipmac.c" -luser32
clang -fobjc-arc -Wall -Werror -framework AppKit -o "$work/read" "$here/clipmac/read.m"
cd "$work"
board=clipmac-$$
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_PASTEBOARD=$board KEAINIE_HOME=$work/home KEAINIE_BASE_STAGE=$work/stage
pid=
trap '[ -z "$pid" ] || kill "$pid" 2>/dev/null || true' EXIT
: > answers.tsv
say() { printf '%s\t%s\n' "$1" "$2" >> answers.tsv; }
read_mac() { ./read "org.keainie.$board"; }
start() {
    : > out.txt
    : > stage/in
    timeout 40 "$base" --ntdll-start "$ntdll" clipmac.exe "$1" > out.txt 2> "$1.err" < "${2:-/dev/null}" &
    pid=$!
}
# 等 out.txt 里有一行 $1，最多 20 秒
until_says() {
    for _ in $(seq 200); do
        if grep -qx "$1" < <(tr -d '\r' < out.txt); then return; fi
        sleep 0.1
    done
    echo "等不到「$1」" >&2
}
stop() {
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    pid=
}
rendered() { tr -d '\r' < out.txt | grep -c '^render' || true; }

rm -f next
mkfifo next
start bad next
exec 3> next
for language in 0804 0411 0412 0404 0409 0408 041e; do
    until_says "ready $language"
    say "bad_$language" "$(read_mac)"
    echo >&3
done
exec 3>&-
wait "$pid" || true

start slow
until_says ready
say slow "$(read_mac) $(rendered)"
stop

start busy
until_says ready
say busy_first "$(read_mac) $(rendered)"
say busy_rest "$(./read "org.keainie.$board" every)"
sleep 6
say busy_later "$(read_mac) $(rendered)"
stop

start own
until_says ready
say own_first "$(read_mac)"
wait "$pid" || true
pid=
say own_later "$(tr -d '\r' < out.txt | tr '\n' ' ')"

start quit
until_says ready
echo quit >> stage/in
wait "$pid" || true
pid=
say quit "$(tr -d '\r' < out.txt | tr '\n' ' ')$(read_mac)"

want=$here/clipmac/expected.tsv
echo "Mac 读剪贴板 $(grep -cxFf "$want" answers.tsv || true) / $(wc -l < "$want" | tr -d ' ')"
diff "$want" answers.tsv
