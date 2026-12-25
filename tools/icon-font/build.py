#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""把 icons.txt 里的图标做成字体 base/crates/host/src/fonts/icons.ttf。

    uv venv 某处 && uv pip install --python 某处/bin/python fonttools==4.60.1 skia-pathops==0.9.2
    某处/bin/python tools/icon-font/build.py [写到哪] [--sheet 图样.html]

同样的源文件每次做出来一个字节都不差（时间写死了）。画法见 icons.txt 开头。
"""
import math
import os
import sys

import pathops
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "..", "base", "crates", "host", "src", "fonts", "icons.ttf")

# 真 Windows Server 2025 上量的（tools/nt-answers/glyphs/families.answer）：两个图标字体都是每 em 2048、上 2048、下 0，
# 图标一律一个 em 宽
EM = 2048
GRID = 32
UNIT = EM / GRID
SPACE = 576
# 斜接的角最多伸出去线宽的几倍
MITER = 4


def number(text):
    """格子换成字体单位（y 还是往下）：合并、描线都在字体单位里算，格子里算太粗"""
    return float(text) * UNIT


def circle(x, y, r):
    path = pathops.Path()
    pen = path.getPen()
    k = r * 0.5522847498
    pen.moveTo((x + r, y))
    pen.curveTo((x + r, y + k), (x + k, y + r), (x, y + r))
    pen.curveTo((x - k, y + r), (x - r, y + k), (x - r, y))
    pen.curveTo((x - r, y - k), (x - k, y - r), (x, y - r))
    pen.curveTo((x + k, y - r), (x + r, y - k), (x + r, y))
    pen.closePath()
    return path


def polygon(points):
    path = pathops.Path()
    pen = path.getPen()
    pen.moveTo(points[0])
    for p in points[1:]:
        pen.lineTo(p)
    pen.closePath()
    return path


def box(x0, y0, x1, y1, r=0):
    if not r:
        return polygon([(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
    path = pathops.Path()
    pen = path.getPen()
    k = r * (1 - 0.5522847498)
    pen.moveTo((x0 + r, y0))
    pen.lineTo((x1 - r, y0))
    pen.curveTo((x1 - k, y0), (x1, y0 + k), (x1, y0 + r))
    pen.lineTo((x1, y1 - r))
    pen.curveTo((x1, y1 - k), (x1 - k, y1), (x1 - r, y1))
    pen.lineTo((x0 + r, y1))
    pen.curveTo((x0 + k, y1), (x0, y1 - k), (x0, y1 - r))
    pen.lineTo((x0, y0 + r))
    pen.curveTo((x0, y0 + k), (x0 + k, y0), (x0 + r, y0))
    pen.closePath()
    return path


def svg(text):
    path = pathops.Path()
    parse_path(text, TransformPen(path.getPen(glyphSet=None), (UNIT, 0, 0, UNIT, 0, 0)))
    return path


def around(x, y, *radii_and_angles):
    return [(x + r * math.cos(a), y + r * math.sin(a)) for r, a in radii_and_angles]


def star(x, y, outer, inner):
    return polygon(around(x, y, *((inner if i % 2 else outer, math.pi * (i / 5 - 0.5)) for i in range(10))))


def gear(x, y, outer, inner, teeth):
    """每个齿四个角：齿根宽、齿顶窄"""
    step, corners = 2 * math.pi / teeth, []
    for i in range(teeth):
        middle = i * step - math.pi / 2
        corners += [(inner, middle - step * 0.32), (outer, middle - step * 0.18)]
        corners += [(outer, middle + step * 0.18), (inner, middle + step * 0.32)]
    return polygon(around(x, y, *corners))


def stroked(path, width, cap=pathops.LineCap.ROUND_CAP, join=pathops.LineJoin.ROUND_JOIN):
    path = pathops.Path(path)
    path.stroke(width * UNIT, cap, join, MITER)
    path.convertConicsToQuads()
    path.simplify(fix_winding=True)
    return path


def joined(a, b, how):
    return pathops.op(a, b, how, fix_winding=True)


class Icons:
    def __init__(self, source):
        self.codes, self.lines, self.dots = {}, {}, []
        name = None
        with open(source, encoding="utf-8") as f:
            for row in f:
                row = row.split("#", 1)[0].rstrip()
                if not row:
                    continue
                words = row.split()
                if row[0] == " ":
                    self.lines[name].append(words)
                    continue
                name, codes = words[0], words[1:]
                if name == "NotDrawn":
                    for part in codes:
                        first, _, last = part.partition("-")
                        self.dots += range(int(first, 16), int(last or first, 16) + 1)
                    continue
                if name in self.lines:
                    raise SystemExit(f"{name} 写了两遍")
                self.lines[name] = []
                self.codes[name] = [int(c, 16) for c in codes]
        self.made = {}

    def path(self, name):
        if name not in self.made:
            self.made[name] = self.draw(self.lines[name])
        return self.made[name]

    def draw(self, rows):
        done = pathops.Path()
        for words in rows:
            what, rest = words[0], words[1:]
            word = what.rstrip("0123456789.")
            width = float(what[len(word):] or 2)
            if word == "clip":
                done = joined(done, box(*map(number, rest)), pathops.PathOp.INTERSECTION)
                continue
            cut = False
            if word == "s":
                add = stroked(svg(" ".join(rest)), width)
            elif word == "f":
                add = svg(" ".join(rest))
            elif word == "fs":
                add = joined(svg(" ".join(rest)), stroked(svg(" ".join(rest)), width), pathops.PathOp.UNION)
            elif word == "x":
                add, cut = stroked(svg(" ".join(rest)), width), True
            elif word in ("o", "d", "cd"):
                add = circle(*map(number, rest))
                add, cut = (stroked(add, width) if word == "o" else add), word == "cd"
            elif word == "r":
                add = stroked(box(*map(number, rest)), width, join=pathops.LineJoin.MITER_JOIN)
            elif word in ("b", "rf", "cb"):
                add, cut = box(*map(number, rest)), word == "cb"
            elif word in ("star", "starf"):
                add = star(*map(number, rest))
                add = add if word == "starf" else stroked(add, width)
            elif word in ("gear", "gearf"):
                add = gear(*map(number, rest[:4]), int(rest[4]))
                add = add if word == "gearf" else stroked(add, width)
            elif word == "rays":
                (x, y, near, far), count = map(number, rest[:4]), int(rest[4])
                add = pathops.Path()
                pen = add.getPen()
                for i in range(count):
                    a, b = around(x, y, *((r, 2 * math.pi * i / count) for r in (near, far)))
                    pen.moveTo(a)
                    pen.lineTo(b)
                    pen.endPath()
                add = stroked(add, width)
            elif word == "dots":
                (x, y, out, r), count = map(number, rest[:4]), int(rest[4])
                add = pathops.Path()
                for i in range(count):
                    (at,) = around(x, y, (out, 2 * math.pi * i / count))
                    add = joined(add, circle(*at, r), pathops.PathOp.UNION)
            elif word == "use":
                add = self.used(rest)
            else:
                raise SystemExit(f"不认得的画法：{' '.join(words)}")
            done = joined(done, add, pathops.PathOp.DIFFERENCE if cut else pathops.PathOp.UNION)
        return done

    def used(self, words):
        path, how = self.path(words[0]), words[1:]
        move = (1, 0, 0, 1, 0, 0)
        if how[:1] == ["flipx"]:
            move = (-1, 0, 0, 1, EM, 0)
        elif how[:1] == ["flipy"]:
            move = (1, 0, 0, -1, 0, EM)
        elif how[:1] == ["at"]:
            x, y, scale = number(how[1]), number(how[2]), float(how[3])
            move = (scale, 0, 0, scale, x, y)
        elif how:
            raise SystemExit(f"不认得的用法：{' '.join(words)}")
        moved = pathops.Path()
        path.draw(TransformPen(moved.getPen(glyphSet=None), move))
        moved.simplify(fix_winding=True)
        return moved


def glyph(path):
    """翻成 y 往上"""
    path = pathops.Path(path)
    path.convertConicsToQuads()
    pen = TTGlyphPen(None)
    # TrueType 的外圈是顺时针的（y 往上看），pathops 的外圈在 y 往下的坐标里也是顺时针的：翻过来正好反了
    path.draw(TransformPen(Cu2QuPen(pen, max_err=1.0, reverse_direction=True), (1, 0, 0, -1, 0, EM)))
    return pen.glyph()


def build(source, out):
    icons = Icons(source)
    empty = TTGlyphPen(None).glyph
    missing = stroked(box(*map(number, (6, 3, 26, 29))), 2, join=pathops.LineJoin.MITER_JOIN)
    glyphs = {".notdef": glyph(missing), "space": empty(), "NotDrawn": glyph(circle(*map(number, (16, 16, 3))))}
    cmap = {0x20: "space", 0xA0: "space"}
    for name, codes in icons.codes.items():
        if not codes:
            raise SystemExit(f"{name} 没有码点")
        glyphs[name] = glyph(icons.path(name))
        for code in codes:
            if code in cmap:
                raise SystemExit(f"{code:04X} 给了两个图")
            cmap[code] = name
    for code in icons.dots:
        if code in cmap:
            raise SystemExit(f"{code:04X} 画了，又写着没画")
        cmap[code] = "NotDrawn"

    font = FontBuilder(EM, isTTF=True)
    font.setupGlyphOrder(list(glyphs))
    font.setupCharacterMap(cmap)
    font.setupGlyf(glyphs)
    table = font.font["glyf"]
    advance = {name: SPACE if name == "space" else EM for name in glyphs}
    font.setupHorizontalMetrics({name: (advance[name], getattr(table[name], "xMin", 0)) for name in glyphs})
    font.setupHorizontalHeader(ascent=EM, descent=0, lineGap=0)
    font.setupNameTable(
        {
            "copyright": "Copyright LexZeon and Keainie contributors. LGPL-2.1-or-later.",
            "familyName": "Keainie Icons",
            "styleName": "Regular",
            "uniqueFontIdentifier": "Keainie Icons 1.0",
            "fullName": "Keainie Icons",
            "version": "Version 1.000",
            "psName": "KeainieIcons",
            "description": "Icons drawn for Keainie from the names in public documentation. Source: tools/icon-font.",
        }
    )
    average = round(sum(advance.values()) / len(advance))
    font.setupOS2(
        version=4,
        sTypoAscender=EM,
        sTypoDescender=0,
        sTypoLineGap=0,
        usWinAscent=EM,
        usWinDescent=0,
        xAvgCharWidth=average,
        usWeightClass=400,
        usWidthClass=5,
        fsType=0,
        fsSelection=0x40,
        sCapHeight=EM,
        sxHeight=EM // 2,
        achVendID="KEAI",
        ulCodePageRange1=1,
        ulCodePageRange2=0,
        usDefaultChar=1,
        usBreakChar=0x20,
        usFirstCharIndex=0x20,
        usLastCharIndex=max(cmap),
    )
    # 图形字体（5），后面几格照真 Windows 的两个：GDI 从它算 tmPitchAndFamily（两个都是 0x17）
    panose = font.font["OS/2"].panose
    panose.bFamilyType, panose.bSerifStyle = 5, 10
    panose.bWeight = panose.bProportion = 1
    font.setupPost(keepGlyphNames=False)
    # 时间写死：同样的源文件做出来一个字节都不差
    font.font.recalcTimestamp = False
    font.font["head"].created = font.font["head"].modified = 3849724800
    font.save(out)
    return icons, glyphs, cmap


def sheet(icons, font, out):
    """每个图 16、32 像素各一遍，给人看的"""
    with open(out, "w", encoding="utf-8") as f:
        f.write(f"<meta charset=utf-8><style>@font-face{{font-family:K;src:url({font})}}")
        f.write("body{font:9px sans-serif;margin:8px}div{display:inline-block;width:88px;height:62px;overflow:hidden}")
        f.write("i{font:normal 32px K;margin-right:6px}b{font:normal 16px K}</style>")
        for name, codes in icons.codes.items():
            f.write(f"<div><i>&#{codes[0]};</i><b>&#{codes[0]};</b><br>{codes[0]:04X} {name}</div>")


if __name__ == "__main__":
    arguments = sys.argv[1:]
    page = None
    if "--sheet" in arguments:
        at = arguments.index("--sheet")
        page = arguments[at + 1]
        del arguments[at : at + 2]
    target = os.path.abspath(arguments[0] if arguments else OUT)
    icons, glyphs, cmap = build(os.path.join(HERE, "icons.txt"), target)
    if page:
        sheet(icons, target, page)
    print(f"{len(icons.codes)} 个图、{len(cmap)} 个码点（{len(icons.dots)} 个还没画），{os.path.getsize(target)} 字节")
