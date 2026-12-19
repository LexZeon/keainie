#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M5「Notepad++、Everything」的验收（手册「总纲 v5」里程碑表：打开、编辑、保存中文文件；搜文件）。
# 用合成输入在 Notepad++ 里打开一个 UTF-8 的中文文件、跳到末尾打一行英文、Ctrl+S 存，读回文件：原来的中文一字不差、多了打的那行，
# 标题照文件名；Everything 那一步还没写（v5-16），先答没过。都过答 0。
#
#   tools/milestones/M5.sh <keainie-base> <ntdll.dll> <Notepad++ 的文件夹> [截图放哪]
#
# Notepad++ 的文件夹是官网 64 位便携版（zip）解出来的，里面有 notepad++.exe。整个文件夹复制到临时文件夹里跑：便携版把设置、
# 开过的文件存在 exe 旁边，不复制的话上一次验收的会带过来。
# 键是 Mac 的键码：End 0x77（带 Control 0x40000 是跳到末尾）、回车 0x24、k e a i n i e、S 0x01。打中文要输入法，是目标清单的 4 档。
# 窗口放副屏（KEAINIE_BASE_SHOW_ON=1，没有副屏放主屏）；合成输入不碰真的鼠标键盘。
# 不碰用户的环境：文件、合成输入的脚本放在临时文件夹，跑完删掉；截图（BMP 换成 PNG）留下给人看。
set -u
base=$1 ntdll=$2 app=$3
shots=${4:-$(pwd)/m5-shots}
export KEAINIE_BASE_SHOW_ON=${KEAINIE_BASE_SHOW_ON:-1}
fail=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; }
bad() { say "  没过 $*"; fail=1; }
ink() { # BMP 里不是底色（右下角那个颜色）的像素有几个，隔一个数一个
    python3 -I -c 'import struct, sys
b = open(sys.argv[1], "rb").read()
at, w, h = struct.unpack_from("<I", b, 10)[0], *struct.unpack_from("<ii", b, 18)
row = (w * 3 + 3) & ~3
px = lambda x, y: b[at + y * row + x * 3: at + y * row + x * 3 + 3]
back = px(w - 1, 0)
print(sum(px(x, y) != back for y in range(0, abs(h), 2) for x in range(0, w, 2)))' "$1"
}
key() { printf 'key %s down %s\nkey %s up %s\n' "$1" "${2:-0}" "$1" "${2:-0}"; }
# 按着 Control 按一个键：照真键盘的次序，先 Control 按下（flagsChanged，左 Control 键码 3B），再按键，再 Control 松开
ctrl() { say "flags 3b 40000"; key "$1" 40000; say "flags 3b 0"; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$shots"
cd "$work" || exit 2
cp -R "$app" npp
python3 -I -c '
lines = ["可爱捏 Notepad++ 测试"]
lines += ["第 %d 行：一个人只有一台 Mac 也能用任意 Windows 软件。" % i for i in range(1, 21)]
open("中文.txt", "w", encoding="utf-8", newline="\r\n").write("\n".join(lines) + "\n")'
cp 中文.txt before.txt

{
    say "wait 8000"
    say "dialog"
    say "shot $shots/open.bmp last"
    ctrl 77
    say "wait 300"
    for k in 28 0E 00 22 2D 22 0E; do key $k; say "wait 100"; done
    key 24
    say "wait 500"
    say "shot $shots/typed.bmp last"
    say "dialog"
    ctrl 01
    say "wait 1500"
    say "dialog"
    say "shot $shots/saved.bmp last"
} >input.txt
KEAINIE_BASE_FAKE_INPUT=input.txt "$base" --ntdll-start "$ntdll" npp/notepad++.exe 中文.txt >run.txt 2>"$shots/stderr.txt" &
pid=$!
for _ in $(seq 160); do
    [ -s "$shots/saved.bmp" ] && break
    sleep 0.25
done
sleep 0.5
pkill -P "$pid" 2>/dev/null
kill "$pid" 2>/dev/null
wait "$pid" 2>/dev/null

say "① 打开中文文件：标题里有文件名，字画出来"
first=$(grep -a MacInput/dialog run.txt | head -1)
case "$first" in
*中文.txt*Notepad++*) ok "标题：${first#*title=}" ;;
*) bad "标题不对：${first#*title=}" ;;
esac
if [ -s "$shots/open.bmp" ] && [ "$(ink "$shots/open.bmp")" -gt 5000 ]; then ok "字画出来了"; else bad "没画出来"; fi
say "② 编辑：跳到末尾打 keainie、回车，标题多了表示改过的 *"
typed=$(grep -a MacInput/dialog run.txt | sed -n 2p)
case "$typed" in
*'*'*中文.txt*) ok "标题：${typed#*title=}" ;;
*) bad "标题没变成改过的：${typed#*title=}" ;;
esac
if [ -s "$shots/typed.bmp" ] && ! cmp -s "$shots/open.bmp" "$shots/typed.bmp"; then ok "画面变了"; else bad "打了字画面没变"; fi
say "③ 保存：Ctrl+S，文件是原来的中文加上 keainie 一行（UTF-8，Windows 换行），标题的 * 没了"
if python3 -I -c 'import sys
before, after = (open(p, "rb").read() for p in sys.argv[1:3])
sys.exit(0 if after == before + b"keainie\r\n" else 1)' before.txt 中文.txt; then
    ok "存对了"
else
    bad "文件不对：$(od -c 中文.txt | tail -3 | head -2 | tr -s ' ')"
fi
saved=$(grep -a MacInput/dialog run.txt | sed -n 3p)
case "$saved" in
*'*'*) bad "标题还带 *：${saved#*title=}" ;;
*中文.txt*) ok "标题：${saved#*title=}" ;;
*) bad "标题不对：${saved#*title=}" ;;
esac
say "④ Everything 建好索引、搜到一个文件"
bad "还没写（v5-16）"

for f in "$shots"/*.bmp; do sips -s format png "$f" --out "${f%.bmp}.png" >/dev/null 2>&1 && rm -f "$f"; done
say "截图在 $shots"
say "$([ $fail = 0 ] && echo 'M5 验收过了' || echo 'M5 验收没过')"
exit $fail
