#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M3「SumatraPDF」的验收（手册「总纲 v5」里程碑表）：用合成输入在 SumatraPDF 里打开一个三页的中文 PDF、
# 翻到下一页、搜一个词跳到第 3 页，三步都过答 0。
#
#   tools/milestones/M3.sh <keainie-base> <ntdll.dll> <SumatraPDF 的文件夹> [截图放哪]
#
# SumatraPDF 的文件夹里要有 SumatraPDF-3.6.1-64.exe（官网的 64 位便携版）。PDF 由 Mac 自带的 cupsfilter 现做：
# 每页 40 行中文，最后一行是这一页的英文查找词 orange1、orange2、orange3（合成输入只能按键，打中文要输入法，那是目标清单的 4 档）。
# 键是 Mac 的键码：PageDown 0x79，F 0x03（带 Control 0x40000），o r a n g e 3、回车。
# 窗口放副屏（KEAINIE_BASE_SHOW_ON=1，没有副屏放主屏）；合成输入不碰真的鼠标键盘。
# 不碰用户的环境：PDF、合成输入的脚本放在临时文件夹，跑完删掉；截图（BMP 换成 PNG）留下给人看。
set -u
# 会开真窗口：没人在用电脑时才跑，跑着时有人来就停（自己在前面看着跑：IDLE_NEED=0）
[ -n "${IDLE_HELD:-}" ] || [ "${IDLE_NEED:-300}" = 0 ] || exec "$(dirname "$0")/idle.sh" bash "$0" "$@"
# 截图里的字按英语核对：底座的界面语言平时跟着 Mac 走
export KEAINIE_BASE_LANG=${KEAINIE_BASE_LANG:-en-US}
base=$1 ntdll=$2 app=$3
shots=${4:-$(pwd)/m3-shots}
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
# 两张 BMP 的页面那块（去掉上面 15% 的工具栏）有几个像素不一样
page_diff() {
    python3 -I -c 'import struct, sys
a, b = (open(p, "rb").read() for p in sys.argv[1:3])
def info(d):
    at, w, h = struct.unpack_from("<I", d, 10)[0], *struct.unpack_from("<ii", d, 18)
    return at, w, h
(ata, w, h), (atb, wb, hb) = info(a), info(b)
if (w, h) != (wb, hb):
    print(w * abs(h)); sys.exit()
row = (w * 3 + 3) & ~3
# BMP 自下而上存，h>0 时第 0 行在最下面：页面那块是 0 .. 85%
rows = range(0, abs(h) * 85 // 100) if h > 0 else range(abs(h) * 15 // 100, abs(h))
print(sum(a[ata + y * row: ata + y * row + w * 3] != b[atb + y * row: atb + y * row + w * 3] for y in rows))' "$1" "$2"
}
key() { printf 'key %s down %s\nkey %s up %s\n' "$1" "${2:-0}" "$1" "${2:-0}"; }

work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
export KEAINIE_HOME=${KEAINIE_HOME:-$work/home}
mkdir -p "$shots"
cd "$work" || exit 2
python3 -I -c '
pages = []
for p in range(1, 4):
    lines = ["可爱捏 PDF 测试 第 %d 页" % p]
    lines += ["第 %d 行：一个人只有一台 Mac 也能用任意 Windows 软件。查找词：苹果%d" % (i, p) for i in range(1, 41)]
    lines.append("这一页的英文查找词：orange%d" % p)
    pages.append("\n".join(lines))
open("zh.txt", "w", encoding="utf-8").write("\f".join(pages))'
cupsfilter -i text/plain -m application/pdf zh.txt >中文.pdf 2>/dev/null
[ -s 中文.pdf ] || { say "cupsfilter 没做出 PDF"; exit 2; }

{
    say "wait 7000"
    say "dialog"
    say "shot $shots/open.bmp last"
    # 先点一下页面，键盘归这个窗口
    say "click 270 400"
    key 79
    say "wait 1500"
    say "shot $shots/next.bmp last"
    # Ctrl+F 照真键盘的次序：Mac 先发 Control 按下（flagsChanged，左 Control 键码 3B），再发 F，再发 Control 松开
    say "flags 3b 40000"
    key 03 40000
    say "flags 3b 0"
    say "wait 800"
    # 照人打字的快慢：一个键隔 0.1 秒，打完停一下再回车（边打边搜每个键都会开一次搜索，连着几毫秒打完时回车会赶在搜索结束以前，
    # 那时「下一个」还没亮，回车不算）
    for k in 1F 0F 00 2D 05 0E 14; do key $k; say "wait 100"; done
    say "wait 500"
    key 24
    say "wait 2000"
    say "shot $shots/find.bmp last"
    say "dialog"
} >input.txt
# 程序复制到这次的临时文件夹里跑：便携版把设置、开过的标签页存在 exe 旁边，不复制的话上一次验收开的文件会带过来
cp "$app/SumatraPDF-3.6.1-64.exe" .
KEAINIE_BASE_FAKE_INPUT=input.txt "$base" --ntdll-start "$ntdll" ./SumatraPDF-3.6.1-64.exe 中文.pdf >run.txt 2>"$shots/stderr.txt" &
pid=$!
for _ in $(seq 120); do
    [ -s "$shots/find.bmp" ] && break
    sleep 0.25
done
sleep 0.5
pkill -P "$pid" 2>/dev/null
kill "$pid" 2>/dev/null
wait "$pid" 2>/dev/null

say "① 打开中文 PDF：窗口标题是文件名，页面画出来"
if grep -q 'MacInput/dialog.title=中文.pdf - SumatraPDF' run.txt; then ok "标题是「中文.pdf - SumatraPDF」"; else bad "标题不对：$(grep -a MacInput/dialog run.txt)"; fi
if [ -s "$shots/open.bmp" ] && [ "$(ink "$shots/open.bmp")" -gt 5000 ]; then ok "页面画出来了"; else bad "页面没画出来"; fi
say "② 翻页：按 PageDown，画面变了"
if [ -s "$shots/next.bmp" ] && ! cmp -s "$shots/open.bmp" "$shots/next.bmp"; then ok "翻到下一页了"; else bad "按 PageDown 画面没变"; fi
say "③ 搜字：Ctrl+F、打 orange3、回车，页面那块和前两张都不一样（只看搜索框里有没有字不算）"
# 打的字要进搜索框：落到页面上会被当成快捷键（比如 g 打开「跳到第几页」），冒出别的窗口也算没过
after=$(grep -a MacInput/dialog run.txt | tail -1)
if [ "$(grep -ac MacInput/dialog run.txt)" -lt 2 ] || [ "${after#*title=中文.pdf - SumatraPDF}" = "$after" ]; then
    bad "搜字时冒出了别的窗口：${after#*title=}"
elif [ -s "$shots/find.bmp" ] && [ "$(page_diff "$shots/next.bmp" "$shots/find.bmp")" -gt 20 ] && [ "$(page_diff "$shots/open.bmp" "$shots/find.bmp")" -gt 20 ]; then
    ok "搜到了、跳过去了"
else bad "搜字以后画面没变"; fi

for f in "$shots"/*.bmp; do sips -s format png "$f" --out "${f%.bmp}.png" >/dev/null 2>&1 && rm -f "$f"; done
say "截图在 $shots"
say "$([ $fail = 0 ] && echo 'M3 验收过了' || echo 'M3 验收没过')"
exit $fail
