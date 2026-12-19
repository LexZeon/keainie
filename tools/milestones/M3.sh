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
key() { printf 'key %s down %s\nkey %s up %s\n' "$1" "${2:-0}" "$1" "${2:-0}"; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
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
    key 03 40000
    say "wait 800"
    for k in 1F 0F 00 2D 05 0E 14 24; do key $k; done
    say "wait 2000"
    say "shot $shots/find.bmp last"
} >input.txt
KEAINIE_BASE_FAKE_INPUT=input.txt "$base" --ntdll-start "$ntdll" "$app/SumatraPDF-3.6.1-64.exe" 中文.pdf >run.txt 2>/dev/null &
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
say "③ 搜字：Ctrl+F、打 orange3、回车，画面和前两张都不一样"
if [ -s "$shots/find.bmp" ] && ! cmp -s "$shots/next.bmp" "$shots/find.bmp" && ! cmp -s "$shots/open.bmp" "$shots/find.bmp"; then ok "搜到了、跳过去了"; else bad "搜字以后画面没变"; fi

for f in "$shots"/*.bmp; do sips -s format png "$f" --out "${f%.bmp}.png" >/dev/null 2>&1 && rm -f "$f"; done
say "截图在 $shots"
say "$([ $fail = 0 ] && echo 'M3 验收过了' || echo 'M3 验收没过')"
exit $fail
