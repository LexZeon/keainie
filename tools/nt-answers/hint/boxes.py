# SPDX-License-Identifier: MIT
"""第二批小字体（也全是自己画的），问的是轮廓和框：圈从哪一点起、IUP 两头舍到一起、字形出了字体说的总框、假的粗体的轮廓。

  python3 -I tools/nt-answers/hint/boxes.py <文件夹>         # 出 path、box、boy、low、edge、mast、fat 七个 .ttf 和 ask.c（要 fontTools）
  tools/ask-windows/ask.sh <文件夹>/ask.c "-lgdi32 -luser32"  # 答案收成 boxes-2025.tsv

path 里有 2 到 5 个点、在不在曲线上各种排法的圈；box、boy 的 head 总框写得比字形小，low 的上下写反，edge 的字形一个比一个往右多伸一点；
mast 是十几个 em 高的柱子和一样长的梁，看斜率；fat 是各种角度的三角、星形、细条、洞。
题名是字体、什么样（bold、slant、spread 是要的字体，turn、lean 这些是 MAT2）、几个像素。"""
import math
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from font import X, Font, push

from fontTools.ttLib import TTFont

OUT = sys.argv[1]


def rect(x0, y0, x1, y1):
    return [(x0, y0), (x0, y1), (x1, y1), (x1, y0)]


def boxed(name, file, head, rects):
    """只有方块的字体，head 的总框（xMin、yMin、xMax、yMax）照写，不照字形算"""
    f = Font(name)
    for i, r in enumerate(rects):
        f.add_points('b%d' % i, [rect(*r)], [])
    f.build(OUT + file)
    if head:
        t = TTFont(OUT + file, recalcBBoxes=False)
        t['head'].xMin, t['head'].yMin, t['head'].xMax, t['head'].yMax = head
        t.save(OUT + file)


# ---- path：前面是 IUP（两头差几个单位，放大以后舍到同一个位置），后面是圈从哪起
path = Font('KNQ Path', upem=2048)
MID = [440, 446, 447, 448, 449, 450, 460]
for a, b in ((449, 447), (447, 449), (448, 448), (450, 447), (447, 450)):
    xs = [a] + MID + [b] + MID[::-1]
    code = [X] + push(0, 100) + ['SCFS[ ]'] + push(len(MID) + 1, 300) + ['SCFS[ ]', 'IUP[1]']
    path.add_points('iup%d_%d' % (a, b), [[(x, 150 * i) for i, x in enumerate(xs)]], code)
IUPS = len(path.order) - 1
SPOT = [(101, 99), (203, 701), (599, 803), (905, 411), (507, -5)]
for n in (2, 3, 4, 5):
    for bits in range(1 << n):
        if n == 5 and bits not in (0b00100, 0b01000, 0b00010, 0b01001, 0b00001, 0b10010, 0b00110):
            continue
        on = [bits >> (n - 1 - i) & 1 for i in range(n)]
        path.add_points('on' + ''.join(map(str, on)), [SPOT[:n]], [], on=on)
path.build(OUT + '/path.ttf')

# ---- 总框比字形小的
BOX = [(100, 100, 300, 300), (-200, 100, 700, 200), (-200, 100, 200, 300), (200, 100, 900, 300), (-400, 100, -200, 300),
       (700, 100, 900, 300), (100, 1000, 300, 1200), (100, -500, 300, -300), (-400, 1000, -200, 1200), (100, 0, 300, 600),
       (20, 50, 430, 300), (-100, -300, 40, 900)]
boxed('KNQ Box', '/box.ttf', (37, -90, 411, 333), BOX)
boxed('KNQ Boy', '/boy.ttf', (-1, -90, 512, 333), [BOX[1], (-60, 100, 560, 300), BOX[2], BOX[3], BOX[11]])
boxed('KNQ Low', '/low.ttf', (37, 333, 411, -90), [BOX[0], BOX[1], (1500, 100, 1700, 300), (100, -500, 300, 1200)])
OVER = range(60, 408, 8)
boxed('KNQ Edge', '/edge.ttf', (0, 0, 256, 300), [(10, 0, 256 + d, 200) for d in OVER])
boxed('KNQ Mast', '/mast.ttf', None, [(0, 0, 200, 16000), (0, 0, 16000, 200), (0, -400, 300, -300)])

# ---- fat：假的粗体的轮廓
R = random.Random(5)
fat = Font('KNQ Fat')


def tri(t, r, clockwise=True, middle=True):
    """半径 r、转了 t 的正三角，边上带不带中点"""
    c = [(r * math.cos(t + k * 2 * math.pi / 3), r * math.sin(t + k * 2 * math.pi / 3)) for k in range(3)]
    if clockwise:
        c = c[::-1]
    c = [tuple(map(round, p)) for p in c]
    out = []
    for a, b in zip(c, c[1:] + c[:1]):
        out += [a, ((a[0] + b[0]) // 2, (a[1] + b[1]) // 2)] if middle else [a]
    return out


def star(n, low, high):
    turns = sorted(R.uniform(0, 2 * math.pi) for _ in range(n))[::-1]
    return [(round(q * math.cos(a)), round(q * math.sin(a))) for a in turns for q in [R.uniform(low, high)]]


def area(ring):
    return sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(ring, ring[1:] + ring[:1]))


def stick(a, long, wide):
    """从 (1000, 1000) 往 a 度伸出去的一根"""
    x, y = 1000 + long * math.cos(math.radians(a)), 1000 + long * math.sin(math.radians(a))
    d = math.hypot(x - 1000, y - 1000)
    nx, ny = -(y - 1000) / d * wide / 2, (x - 1000) / d * wide / 2
    p = ((1000 + nx, 1000 + ny), (x + nx, y + ny), (x - nx, y - ny), (1000 - nx, 1000 - ny))
    return [(round(a), round(b)) for a, b in p]


def ring(rx, ry, way):
    """二次曲线的椭圆：八个控制点全不在曲线上"""
    k = 1 / math.cos(math.pi / 8)
    at = lambda i: way * (i + .5) * math.pi / 4
    return [(round(1000 + rx * k * math.cos(at(i))), round(1000 + ry * k * math.sin(at(i)))) for i in range(8)]


fat.add_points('dirs', [tri(math.radians(2.5 * i + .3), 3000) for i in range(48)], [])
fat.add_points('stars', [star(9, 800, 3000) for _ in range(30)], [])
small = []
while len(small) < 40:
    n, x, y = R.choice((3, 4, 5)), R.randint(0, 3000), R.randint(0, 3000)
    q = [(x + R.randint(0, 60), y + R.randint(0, 60)) for _ in range(n)]
    if area(q) < 0:
        small.append(q)
fat.add_points('small', small, [])
sizes = ((400, 3), (400, 12), (400, 40), (60, 200))
fat.add_points('sticks', [stick(a, long, wide) for a in range(5, 360, 24) for long, wide in sizes], [])
fat.add_points('ccw', [tri(.3, 2000, False), tri(1.1, 900, False)], [])
fat.add_points('hole', [tri(.3, 3000), tri(1.1, 900, False), tri(.7, 500)], [])
right = lambda ring: [(x + 5000, y) for x, y in ring]
fat.add_points('apart', [tri(.3, 3000, False), right(tri(1.1, 900)), right(tri(.5, 400, False))], [])
fat.add_points('rings', [ring(900, 700, -1), ring(801, 633, 1), ring(77, 205, -1)], [], on=[0] * 24)
fat.add_points('odd', [
    [(0, 0), (0, 500), (0, 500), (500, 500), (500, 0)], [(1000, 0), (1000, 500), (1000, 200), (1500, 100)],
    [(2000, 0), (2300, 400)], [(3000, 0), (3000, 300), (3000, 600), (3400, 600), (3200, 600), (3400, 0)],
    [(4000, 0)] * 3, [(5000, 0), (5100, 500), (5200, 1000), (5400, 1000), (5300, 500), (5200, 0)]], [])
DENT = (-300, -20, -3, 3, 20, 300)
fat.add_points('horns', [[(0, 0), (200, 900 + 30 * i), (400, 0)] for i in range(3)]
               + [[(1000, 0), (1000, 700), (1200, 700 + t), (1400, 700), (1400, 0)] for t in DENT]
               + [[(2000, 900), (2400, 900), (2400, 200), (2200, 200 + t), (2000, 200)] for t in DENT], [])
fat.build(OUT + '/fat.ttf')

ASK = r'''/* SPDX-License-Identifier: MIT
 * boxes.py 写出来的：拿自己造的字体问真 Windows 的 GDI 轮廓从哪起、框怎么切、假的粗体怎么加粗。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static HDC dc;
static void use(const char *face, int height, int width, int weight, int italic)
{
    static HFONT now;
    HFONT f = CreateFontA(height, width, 0, 0, weight, italic, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, 0, 0, 0, face);
    SelectObject(dc, f);
    if (now) DeleteObject(now);
    now = f;
}
/* 题目的名字、字形号、格式、多少字节、GLYPHMETRICS、数据 */
static void one(const char *tag, unsigned g, UINT format, const MAT2 *m)
{
    static BYTE b[1 << 20];
    GLYPHMETRICS gm;
    DWORD got, i;
    memset(&gm, 0, sizeof gm);
    memset(b, 0, sizeof b);
    got = GetGlyphOutlineW(dc, g, format | GGO_GLYPH_INDEX, &gm, sizeof b, b, m);
    printf("%s %u %x %ld %u,%u,%ld,%ld,%d,%d ", tag, g, format, (long)got, gm.gmBlackBoxX, gm.gmBlackBoxY, gm.gmptGlyphOrigin.x, gm.gmptGlyphOrigin.y, gm.gmCellIncX, gm.gmCellIncY);
    if (got != GDI_ERROR && format)
        for (i = 0; i < got; i++) printf("%02x", b[i]);
    printf("\n");
}
/* GetCharABCWidthsI 的 A、B、C，GetCharWidthI 的宽 */
static void abc(const char *tag, unsigned g)
{
    ABC a = {-9999, 9999, -9999};
    int w = -9999;
    BOOL ok = GetCharABCWidthsI(dc, g, 1, NULL, &a);
    GetCharWidthI(dc, g, 1, NULL, &w);
    printf("%s %u abc %d %d,%u,%d %d\n", tag, g, ok, a.abcA, a.abcB, a.abcC, w);
}
/* FIXED 是 {16 位的小数, 整数}；tilt 是转 60 度 */
static const struct { const char *name; MAT2 m; } mats[] = {
    {"", {{0, 1}, {0, 0}, {0, 0}, {0, 1}}}, {"turn", {{0, 0}, {0, 1}, {0, -1}, {0, 0}}}, {"back", {{0, 0}, {0, -1}, {0, 1}, {0, 0}}},
    {"flip", {{0, 1}, {0, 0}, {0, 0}, {0, -1}}}, {"mirror", {{0, -1}, {0, 0}, {0, 0}, {0, 1}}}, {"wide", {{0, 2}, {0, 0}, {0, 0}, {0, 1}}},
    {"high", {{0, 1}, {0, 0}, {0, 0}, {0, 2}}}, {"half", {{0x8000, 0}, {0, 0}, {0, 0}, {0x8000, 0}}}, {"lean", {{0, 1}, {0, 0}, {0x4000, 0}, {0, 1}}},
    {"tilt", {{0x8000, 0}, {0xddb4, 0}, {0x224c, -1}, {0x8000, 0}}}};
enum { SAME, TURN, BACK, FLIP, MIRROR, WIDE, HIGH, HALF, LEAN, TILT };
/* 一个字体一个样子一个字号，字形 from 到 to（不含），formats 里每位一种格式（第 7 位是 abc） */
static void ask(const char *face, const char *name, const char *look, int size, int mat, unsigned from, unsigned to, unsigned formats)
{
    char tag[40];
    unsigned g, f;
    use(face, -size, strstr(look, "spread") ? size : 0, strstr(look, "bold") ? 700 : 400, strstr(look, "slant") != NULL);
    sprintf(tag, "%s%s%s%d", name, look, mats[mat].name, size);
    for (g = from; g < to; g++)
        for (f = 0; f < 8; f++)
            if (formats >> f & 1) {
                if (f == 7) abc(tag, g);
                else one(tag, g, f, &mats[mat].m);
            }
}
#define EACH(LIST) for (k = 0; k < sizeof LIST / sizeof *LIST; k++)
int main(void)
{
    static const int iup[] = {8, 9, 10, 11, 16}, small[] = {7, 16, 21}, big[] = {24, 51, 100}, bold[] = {51, 60, 101, 151}, boy[] = {9, 24, 64, 128, 200};
    static const int edge[] = {48, 128, 151, 200, 300}, mast[] = {40, 51, 100, 151, 400}, over[] = {TURN, MIRROR, WIDE, HIGH};
    static const int every[] = {SAME, TURN, WIDE, HIGH, LEAN, TILT};
    static const char *const looks[] = {"", "slant", "bold", "boldslant"};
    static char out[1 << 16];
    DWORD n;
    unsigned k, j, l;
    setvbuf(stdout, out, _IOFBF, sizeof out);
    dc = CreateCompatibleDC(NULL);
FONTS
    EACH(iup) ask("KNQ Path", "path", "", iup[k], SAME, 1, IUPS + 1, 4);
    ask("KNQ Path", "path", "", 32, SAME, IUPS + 1, PATH, 0xe);
    ask("KNQ Path", "path", "", 32, LEAN, IUPS + 1, PATH, 4);
    EACH(small) {
        ask("KNQ Box", "box", "bold", small[k], SAME, 0, BOX, 0xc5);
        ask("KNQ Box", "box", "", small[k], SAME, 0, BOX, 0xc7);
        for (j = TURN; j <= LEAN; j++)
            if (j != HIGH) ask("KNQ Box", "box", "", small[k], j, 0, BOX, 0x21);
        ask("KNQ Box", "box", "slant", small[k], SAME, 0, BOX, 0xc1);
        ask("KNQ Box", "box", "spread", small[k], SAME, 0, BOX, 0x81);
    }
    EACH(big) {
        ask("KNQ Box", "box", "", big[k], SAME, 0, BOX, 0x85);
        for (j = 0; j < 4; j++) ask("KNQ Box", "box", "", big[k], over[j], 0, BOX, 1);
    }
    EACH(bold) {
        ask("KNQ Box", "box", "bold", bold[k], SAME, 0, BOX, 0x85);
        for (j = 0; j < 4; j++) ask("KNQ Box", "box", "bold", bold[k], over[j], 0, BOX, 1);
    }
    ask("KNQ Box", "box", "boldslant", 51, SAME, 0, BOX, 0x85);
    ask("KNQ Box", "box", "slant", 40, SAME, 0, BOX, 0x85);
    for (j = 0; j < 4; j++) ask("KNQ Box", "box", "boldslant", 51, over[j], 0, BOX, 1), ask("KNQ Box", "box", "slant", 40, over[j], 0, BOX, 1);
    EACH(boy) {
        ask("KNQ Boy", "boy", "", boy[k], SAME, 0, BOY, 0x85);
        for (j = 0; j < 4; j++) ask("KNQ Boy", "boy", "", boy[k], over[j], 0, BOY, 1);
    }
    ask("KNQ Low", "low", "", 16, SAME, 0, LOW, 0x81), ask("KNQ Low", "low", "", 64, SAME, 0, LOW, 0x81);
    ask("KNQ Low", "low", "", 16, TURN, 0, LOW, 1);
    EACH(edge)
        for (l = 0; l < 4; l += 2) ask("KNQ Edge", "edge", looks[l], edge[k], SAME, 1, EDGE, 1), ask("KNQ Edge", "edge", looks[l], edge[k], WIDE, 1, EDGE, 1);
    EACH(mast)
        for (l = 0; l < 4; l++)
            for (j = 0; j < 6; j++) ask("KNQ Mast", "mast", looks[l], mast[k], every[j], 1, MAST, 4);
    ask("KNQ Fat", "fat", "bold", 16, SAME, 1, FAT, 4);
    ask("KNQ Fat", "fat", "bold", 51, SAME, 5, FAT, 4);
    ask("KNQ Fat", "fat", "bold", 400, SAME, 1, FAT, 4);
    ask("KNQ Fat", "fat", "bold", 400, TURN, 5, FAT, 4);
    ask("KNQ Fat", "fat", "bold", 400, LEAN, 5, FAT, 4);
    ask("KNQ Fat", "fat", "boldslant", 400, SAME, 5, FAT, 4);
    fflush(stdout);
    return 0;
}
'''
with open(OUT + '/ask.c', 'w', encoding='utf-8') as out:
    names = ('path', 'box', 'boy', 'low', 'edge', 'mast', 'fat')
    top, rest = ASK.split('static HDC dc;', 1)
    out.write(top)
    for name in names:
        data = open('%s/%s.ttf' % (OUT, name), 'rb').read()
        out.write('static const unsigned char font_%s[] = {%s};\n' % (name, ','.join(map(str, data))))
        out.write('#define %s %d\n' % (name.upper(), len(TTFont('%s/%s.ttf' % (OUT, name)).getGlyphOrder())))
    out.write('#define IUPS %d\nstatic HDC dc;' % IUPS)
    add = '    AddFontMemResourceEx((void *)font_%s, sizeof font_%s, NULL, &n);'
    out.write(rest.replace('FONTS', '\n'.join(add % (name, name) for name in names)))
