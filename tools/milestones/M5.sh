#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M5「Notepad++、Everything」的验收（手册「总纲 v5」里程碑表：打开、编辑、保存中文文件；搜文件）。
# 用合成输入在 Notepad++ 里打开一个 UTF-8 的中文文件、跳到末尾打一行英文、Ctrl+S 存，读回文件：原来的中文一字不差、多了打的那行，
# 标题照文件名；再在 Everything 里按文件夹建索引、搜 keainie，把结果导出成 CSV 读回来：搜到的正好是该有的那几个文件（有中文名、
# 有子文件夹里的），大小、修改时间和 Mac 上的一样。都过答 0。
#
#   tools/milestones/M5.sh <keainie-base> <ntdll.dll> <Notepad++ 的文件夹> <Everything 的文件夹> [截图放哪]
#
# Everything 的文件夹是官网 64 位便携版（zip）解出来的，里面有 everything.exe。按文件夹建索引不要管理员、不要服务（官网
# 「Folder Indexing」）：Everything.ini 里关掉自动收 NTFS 卷、关掉服务，folders 给临时文件夹里那个放测试文件的文件夹（Z 盘是 Mac 的根）。
# 按卷建索引要读 NTFS 的主文件表，是另一条路（目标清单的下一档）。
# Notepad++ 的文件夹是官网 64 位便携版（zip）解出来的，里面有 notepad++.exe。整个文件夹复制到临时文件夹里跑：便携版把设置、
# 开过的文件存在 exe 旁边，不复制的话上一次验收的会带过来。
# 键是 Mac 的键码：End 0x77（带 Control 0x40000 是跳到末尾）、回车 0x24、k e a i n i e、S 0x01。打中文要输入法，是目标清单的 4 档。
# 窗口放副屏（KEAINIE_BASE_SHOW_ON=1，没有副屏放主屏）；合成输入不碰真的鼠标键盘。
# 不碰用户的环境：文件、合成输入的脚本放在临时文件夹，跑完删掉；截图（BMP 换成 PNG）留下给人看。
set -u
# 会开真窗口：没人在用电脑时才跑，跑着时有人来就停（自己在前面看着跑：IDLE_NEED=0）
[ -n "${IDLE_HELD:-}" ] || [ "${IDLE_NEED:-300}" = 0 ] || exec "$(dirname "$0")/idle.sh" bash "$0" "$@"
# 截图里的字按英语核对：底座的界面语言平时跟着 Mac 走
export KEAINIE_BASE_LANG=${KEAINIE_BASE_LANG:-en-US}
base=$1 ntdll=$2 app=$3 everything=$4
shots=${5:-$(pwd)/m5-shots}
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

work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
export KEAINIE_HOME=${KEAINIE_HOME:-$work/home}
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
# Everything：放测试文件的文件夹（一个中文名的在子文件夹里、一个不该搜到的），按它建索引，带 -search keainie 开，Ctrl+S 导出结果
real=$(pwd -P)
mkdir -p data/子文件夹 ev
printf 'keainie' >data/keainie-一.txt
head -c 123456 /dev/zero >data/子文件夹/keainie-找我.bin
printf 'other' >data/别的.txt
touch -t 202501020304.05 data/子文件夹/keainie-找我.bin
cp "$everything/everything.exe" ev/
printf '[Everything]\r\napp_data=0\r\nauto_include_fixed_volumes=0\r\nauto_include_removable_volumes=0\r\nallow_everything_service=0\r\nfolders=%s\r\nfolder_monitor_changes=1\r\n' \
    "Z:$(printf '%s' "$real/data" | tr / '\\')" >ev/Everything.ini
{
    say "wait 9000"
    say "dialog"
    say "shot $shots/everything.bmp last"
    ctrl 01
    say "wait 2500"
    say "dialog"
    # found.csv：f o u n d . c s v
    for k in 03 1F 20 2D 02 2F 08 01 09; do key $k; say "wait 100"; done
    key 24
    say "wait 2500"
} >ev-input.txt
(cd ev && KEAINIE_BASE_FAKE_INPUT=../ev-input.txt "$base" --ntdll-start "$ntdll" everything.exe -search keainie >../ev-run.txt 2>"$shots/ev-stderr.txt") &
pid=$!
for _ in $(seq 120); do
    [ -s ev/found.csv ] && break
    sleep 0.25
done
sleep 0.5
pkill -P "$pid" 2>/dev/null
kill "$pid" 2>/dev/null
wait "$pid" 2>/dev/null
say "④ Everything：按文件夹建好索引，搜 keainie 搜到该有的两个文件，大小、修改时间对"
searched=$(grep -a MacInput/dialog ev-run.txt | head -1)
case "$searched" in
*'keainie - Everything'*) ok "标题：${searched#*title=}" ;;
*) bad "标题不对：${searched#*title=}" ;;
esac
# 导出的是 UTF-8 的 CSV：完整路径（带引号）、大小、修改时间（1601 年起的 100 纳秒）、建立时间、属性
if python3 -I -c 'import csv, os, sys
real, path = sys.argv[1:3]
rows = list(csv.reader(open(path, encoding="utf-8-sig")))[1:]
want = {}
for name in ("keainie-一.txt", "子文件夹/keainie-找我.bin"):
    st = os.stat(os.path.join(real, "data", name))
    want["Z:" + os.path.join(real, "data", name).replace("/", "\\")] = (st.st_size, st.st_mtime_ns // 100 + 116444736000000000)
got = {r[0]: (int(r[1]), int(r[2])) for r in rows}
print("    搜到 %d 个：%s" % (len(got), "、".join(sorted(os.path.basename(k.replace("\\", "/")) for k in got))))
sys.exit(0 if got == want else 1)' "$real" ev/found.csv; then
    ok "搜到的、大小、修改时间都对"
else
    bad "导出的结果不对：$(head -c 600 ev/found.csv 2>/dev/null)"
fi

for f in "$shots"/*.bmp; do sips -s format png "$f" --out "${f%.bmp}.png" >/dev/null 2>&1 && rm -f "$f"; done
say "截图在 $shots"
say "$([ $fail = 0 ] && echo 'M5 验收过了' || echo 'M5 验收没过')"
exit $fail
