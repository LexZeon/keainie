# SPDX-License-Identifier: MIT
"""造问真 Windows 用的小字体（全是自己画的），再写出 ask.c：每个字形是一道题，程序把算出来的数写进自己的点里，用 GetGlyphOutlineW 读回来。

  python3 -I tools/nt-answers/hint/make.py <文件夹>          # 出 one.ttf、two.ttf、draw.ttf、ask.c（要 fontTools）
  tools/ask-windows/ask.sh <文件夹>/ask.c "-lgdi32 -luser32"  # 答案收成 windows-2025.tsv

one 是指令一条条问（1024 单位、16 像素，字体单位就是 1/64 像素），two 是舍入（2048 单位、七个字号），draw 是怎么涂成点阵。
底座照这几个字体跑一遍，和答案逐行比（base/crates/nt/tests/hint.rs）。"""
import array
import math
import random
import sys

OUT = sys.argv[1]

from fontTools.fontBuilder import FontBuilder
from fontTools.ttLib.tables._g_l_y_f import Glyph, GlyphCoordinates, GlyphComponent
from fontTools.ttLib.tables import ttProgram
from fontTools.ttLib import newTable

def prog(lines):
    p = ttProgram.Program()
    out = []
    for l in lines:
        out += [l] if isinstance(l, str) else l
    p.fromAssembly(out)
    p.getBytecode()
    return p

def push(*v):
    out = []
    v = list(v)
    while v:
        part, v = v[:200], v[200:]
        if all(0 <= x < 256 for x in part): out.append('NPUSHB[ ] ' + ' '.join(map(str, part)))
        else: out.append('NPUSHW[ ] ' + ' '.join(map(str, part)))
    return out

X, Y = 'SVTCA[1]', 'SVTCA[0]'
RESET = [X, 'RTG[ ]', push(1), 'SZPS[ ]']

class Font:
    def __init__(self, name, upem=1024, cvt=(), storage=64, fpgm=(), prep=(), flags=0x1b, twilight=64):
        self.name, self.upem, self.cvt, self.storage, self.fpgm, self.prep, self.flags = name, upem, list(cvt), storage, fpgm, prep, flags
        self.glyphs, self.metrics, self.info = {}, {}, {}
        self.order, self.extra, self.twilight = ['.notdef'], {}, twilight
        self.add_points('.notdef', [[(0, 0), (0, 700), (500, 700), (500, 0)]], [], 512)

    def add_points(self, name, contours, code, advance=512, lsb=None, on=None):
        g = Glyph()
        pts = [p for c in contours for p in c]
        g.numberOfContours = len(contours)
        g.coordinates = GlyphCoordinates(pts)
        g.flags = array.array('B', on or [1] * len(pts))
        g.endPtsOfContours, n = [], 0
        for c in contours:
            n += len(c); g.endPtsOfContours.append(n - 1)
        g.program = prog(code) if not isinstance(code, bytes) else raw(code)
        self.glyphs[name] = g
        if name not in self.order: self.order.append(name)
        self.metrics[name] = (advance, min(p[0] for p in pts) if lsb is None else lsb)

    # outputs：每个是一段程序，跑完在栈顶留一个数。pre：先跑的；work：另一圈点（26.6 就是坐标，字号等于 upem/64 时）
    def ask(self, name, outputs, pre=(), work=None, advance=512):
        n = len(outputs) + 1
        w = lambda k: n + k
        contours = [[(0, 64 * i) for i in range(n)]]
        if work: contours += work if isinstance(work[0], list) else [work]
        code = list(pre(w) if callable(pre) else pre)
        for i, o in enumerate(outputs):
            o = o(w) if callable(o) else o
            code += [o if isinstance(o, list) else [o], RESET, push(i), 'SWAP[ ]', 'SCFS[ ]']
        self.add_points(name, contours, [x for c in code for x in (c if isinstance(c, list) else [c])], advance)
        self.info[name] = len(outputs)

    def composite(self, name, parts, code=None, advance=512, lsb=0):
        g = Glyph(); g.numberOfContours = -1; g.components = []
        for base, x, y, flags, extra in parts:
            c = GlyphComponent(); c.glyphName, c.x, c.y, c.flags = base, x, y, flags
            for k, v in extra.items(): setattr(c, k, v)
            g.components.append(c)
        if code: g.program = prog(code)
        self.glyphs[name] = g; self.order.append(name); self.metrics[name] = (advance, lsb)

    def build(self, path):
        fb = FontBuilder(self.upem, isTTF=True)
        fb.setupGlyphOrder(self.order)
        fb.setupCharacterMap({0x100 + i: g for i, g in enumerate(self.order)} | {32: '.notdef'})
        import fontTools.ttLib.tables._g_l_y_f as gl
        fb.font['loca'], fb.font['glyf'] = newTable('loca'), newTable('glyf')
        fb.font['glyf'].glyphs, fb.font['glyf'].glyphOrder = self.glyphs, self.order
        fb.setupHorizontalMetrics(self.metrics)
        fb.setupHorizontalHeader(ascent=800, descent=-224)
        fb.setupOS2(sTypoAscender=800, sTypoDescender=-224, usWinAscent=800, usWinDescent=224, xAvgCharWidth=512)
        fb.setupNameTable({'familyName': self.name, 'styleName': 'Regular', 'uniqueFontIdentifier': self.name + ' 1', 'fullName': self.name, 'psName': self.name.replace(' ', ''), 'version': 'Version 1.0'})
        fb.setupPost(keepGlyphNames=False)
        f = fb.font
        f['head'].flags = self.flags
        if self.cvt:
            f['cvt '] = newTable('cvt '); f['cvt '].values = array.array('h', self.cvt)
        for tag, code in (('fpgm', self.fpgm), ('prep', self.prep)):
            if code:
                f[tag] = newTable(tag); f[tag].program = prog(code) if not isinstance(code, bytes) else raw(code)
        m = f['maxp']
        m.maxZones, m.maxTwilightPoints, m.maxStorage = 2, self.twilight, self.storage
        m.maxFunctionDefs, m.maxInstructionDefs, m.maxStackElements = 32, 8, 512
        m.maxSizeOfInstructions = 8192
        for tag, t in self.extra.items(): f[tag] = t
        f.recalcBBoxes = True
        f.save(path)
        # fontTools 会照字形重算 maxp 的点数；程序长度按真的写
        return path

def raw(b):
    p = ttProgram.Program(); p.fromBytecode(b); return p


# ---- 一条条指令
CVT = [0, 80, -80, 100, 132, 133, 131, 64, 1, -1, 3, -3, 333, -333, 1023, 30, 200, 1000, 500, -500]
# cvt 0:0 1:80 2:-80 3:100 4:132 5:133 6:131 7:64 8:1 9:-1 10:3 11:-3 12:333 13:-333 14:1023 15:30 16:200 17:1000 18:500 19:-500
f = Font('KNQ One', cvt=CVT, prep=push(5, 11) + ['WS[ ]'], fpgm=push(3) + ['FDEF[ ]', 'POP[ ]', 'ENDF[ ]'] + push(4) + ['FDEF[ ]', 'ENDF[ ]'])
v = lambda *a: push(*a)
# --- 1 环境
f.ask('info', [v(1 << s) + ['GETINFO[ ]'] for s in range(15)] + [v(0x7fff) + ['GETINFO[ ]']])
f.ask('env', [['MPPEM[ ]'], [Y, 'MPPEM[ ]'], ['MPS[ ]'], v(0) + ['RS[ ]'], v(5) + ['RS[ ]'], v(6) + ['RS[ ]']])
f.ask('store_w', [v(5, 77) + ['WS[ ]'] + v(5) + ['RS[ ]'], v(3, 777) + ['WCVTP[ ]'] + v(3) + ['RCVT[ ]'], v(3, 777) + ['WCVTF[ ]'] + v(3) + ['RCVT[ ]']])
f.ask('store_r', [v(5) + ['RS[ ]'], v(3) + ['RCVT[ ]']])
f.ask('cvts', [v(i) + ['RCVT[ ]'] for i in range(len(CVT))])
f.ask('wcvtf', [v(0, x) + ['WCVTF[ ]'] + v(0) + ['RCVT[ ]'] for x in (1, -1, 3, -3, 5, -5, 77, -77, 333, -333, 1023, -1023, 12345, -12345)])
# --- 2 算术
NUM = [(1, 32), (-1, 32), (1, 31), (-1, 31), (1, 33), (-1, 33), (3, 32), (-3, 32), (5, 77), (-5, 77), (100, 100), (-100, 100), (3000, 3000), (7, -9), (-7, -9), (0, 5)]
f.ask('mul', [v(a, b) + ['MUL[ ]'] for a, b in NUM])
f.ask('div', [v(a, b) + ['DIV[ ]'] for a, b in NUM if b] + [v(a, b) + ['DIV[ ]'] for a, b in ((1, 3), (2, 3), (-1, 3), (-2, 3), (1, 128), (3, 128), (-1, 128), (-3, 128), (1000, 7), (-1000, 7), (1000, -7))])
f.ask('bigmul', [v(30000, 30000) + ['MUL[ ]'] + v(6400) + ['DIV[ ]'], v(30000, 30000) + ['MUL[ ]'] + v(30000) + ['MUL[ ]'] + v(30000) + ['DIV[ ]'] + v(6400) + ['DIV[ ]']])
VAL = [-97, -96, -95, -65, -64, -63, -49, -48, -47, -33, -32, -31, -17, -16, -15, -1, 0, 1, 15, 16, 17, 31, 32, 33, 47, 48, 49, 63, 64, 65, 95, 96, 97]
for name, r in (('rtg', 'RTG[ ]'), ('rthg', 'RTHG[ ]'), ('rtdg', 'RTDG[ ]'), ('rdtg', 'RDTG[ ]'), ('rutg', 'RUTG[ ]'), ('roff', 'ROFF[ ]')):
    f.ask('round_' + name, [[r] + v(x) + ['ROUND[00]'] for x in VAL])
for n in (0x00, 0x08, 0x48, 0x4f, 0x51, 0x68, 0x75, 0x79, 0x80, 0x9a, 0xb7, 0xc8):
    f.ask('sround_%02x' % n, [v(n) + ['SROUND[ ]'] + v(x) + ['ROUND[00]'] for x in VAL])
for n in (0x08, 0x48, 0x75, 0xb7):
    f.ask('s45round_%02x' % n, [v(n) + ['S45ROUND[ ]'] + v(x) + ['ROUND[00]'] for x in VAL])
f.ask('round_colors', [v(x) + ['ROUND[%s]' % c] for c in ('01', '10', '11') for x in (-33, -32, 31, 32, 33, 64)])
f.ask('nround', [v(x) + ['NROUND[%s]' % c] for c in ('00', '01', '10', '11') for x in (-33, 31, 33)])
f.ask('oddeven', [v(x) + ['ODD[ ]'] for x in VAL] )
f.ask('even', [v(x) + ['EVEN[ ]'] for x in VAL] + [['RDTG[ ]'] + v(x) + ['ODD[ ]'] for x in (63, 64, -1, -64, -65)])
f.ask('floor', [v(x) + ['FLOOR[ ]'] for x in VAL])
f.ask('ceil', [v(x) + ['CEILING[ ]'] for x in VAL])
f.ask('logic', [v(5, 0) + ['AND[ ]'], v(5, 7) + ['AND[ ]'], v(5, 0) + ['OR[ ]'], v(0) + ['NOT[ ]'], v(9) + ['NOT[ ]'], v(-5) + ['ABS[ ]'], v(1, 2) + ['LT[ ]'], v(1, 2) + ['GT[ ]'], v(-1, -2) + ['MAX[ ]'], v(-1, -2) + ['MIN[ ]'], ['DEPTH[ ]'], v(1, 2, 3) + ['ROLL[ ]', 'POP[ ]', 'POP[ ]'], v(1, 2, 3) + ['ROLL[ ]', 'POP[ ]', 'SWAP[ ]', 'POP[ ]'], v(1, 2, 3) + ['ROLL[ ]', 'SWAP[ ]', 'POP[ ]', 'SWAP[ ]', 'POP[ ]']])
f.ask('calls', [v(9, 2, 4) + ['LOOPCALL[ ]'], v(9, 0, 3) + ['LOOPCALL[ ]'], v(9, -1, 3) + ['LOOPCALL[ ]'], v(1, 2, 9, 2, 3) + ['LOOPCALL[ ]']])
f.ask('noops', [v(9, 1) + ['AA[ ]'], v(9, 1) + ['SANGW[ ]'], v(9, 1) + ['SCANCTRL[ ]'], v(9, 1) + ['SCANTYPE[ ]']])
# --- 3 向量
VEC = [(64, 0), (0, 64), (64, 64), (-64, 64), (192, 256), (-192, -256), (64, 128), (1000, 1), (1, 1000), (37, 91), (91, -37), (640, 641), (2, 3)]
for name, op, get in (('spvtl0', 'SPVTL[0]', 'GPV[ ]'), ('spvtl1', 'SPVTL[1]', 'GPV[ ]'), ('sfvtl0', 'SFVTL[0]', 'GFV[ ]')):
    outs = []
    for i in range(len(VEC)):
        outs += [lambda w, i=i: v(w(0), w(i + 1)) + [op, get, X, 'POP[ ]'], lambda w, i=i: v(w(0), w(i + 1)) + [op, get, X, 'SWAP[ ]', 'POP[ ]']]
    f.ask(name, outs, work=[(0, 0)] + VEC)
def vecs(cases, op, get):
    outs = []
    for x, y in cases:
        outs += [v(x, y) + [op, get, X, 'POP[ ]'], v(x, y) + [op, get, X, 'SWAP[ ]', 'POP[ ]']]
    return outs
f.ask('spvfs', vecs([(3, 4), (16384, 0), (11585, 11585), (100, -100), (0, 0), (16384, 16384), (-9830, 13107)], 'SPVFS[ ]', 'GPV[ ]'))
f.ask('sfvfs', vecs([(3, 4), (16384, 0), (11585, 11585), (-9830, 13107)], 'SFVFS[ ]', 'GFV[ ]'))
f.ask('samepoint', [lambda w: v(w(0), w(1)) + ['SPVTL[0]', 'GPV[ ]', X, 'POP[ ]'], lambda w: v(w(0), w(1)) + ['SPVTL[0]', 'GPV[ ]', X, 'SWAP[ ]', 'POP[ ]'], lambda w: v(w(0), w(1)) + ['SPVTL[1]', 'GPV[ ]', X, 'SWAP[ ]', 'POP[ ]']], work=[(50, 50), (50, 50), (90, 10)])
# 投影
PTS = [(0, 0), (100, 0), (0, 100), (33, 77), (-33, -77), (1, 0), (0, 1), (500, 321), (-500, 321)]
f.ask('project', [lambda w, k=k, i=i: v(w(9), w(10 + k)) + ['SPVTL[0]'] + v(w(i)) + ['GC[0]'] for k in range(3) for i in range(len(PTS))], work=PTS + [(0, 0), (64, 64), (64, 128), (300, -400)])
f.ask('md', [lambda w, k=k, op=op: v(w(4), w(5 + k)) + ['SPVTL[0]'] + v(w(3), w(1)) + [op] for k in range(3) for op in ('MD[0]', 'MD[1]')] + [lambda w: v(w(1), 250) + ['SCFS[ ]'] + v(w(3), w(1)) + ['MD[0]'], lambda w: v(w(3), w(1)) + ['MD[1]'], lambda w: v(w(1), w(3)) + ['MD[0]'], lambda w: v(w(1)) + ['GC[0]'], lambda w: v(w(1)) + ['GC[1]']], work=[(0, 0), (100, 7), (0, 100), (33, 77), (0, 0), (64, 64), (64, 128), (300, -400)])
# 移动：投影、自由不同方向
def move(k, fvec, dist, name):
    f.ask(name, [lambda w: v(w(0)) + ['GC[0]'], lambda w: [Y] + v(w(0)) + ['GC[0]']], pre=lambda w: v(w(1), w(2)) + ['SPVTL[0]'] + v(w(1), w(3)) + ['SFVTL[0]'] + v(w(0), dist) + ['SCFS[ ]'], work=[(40, 25), (0, 0), k, fvec])
move((64, 64), (64, 0), 100, 'move_a'); move((64, 0), (64, 128), 100, 'move_b'); move((64, 128), (128, -10), 300, 'move_c')
move((64, 0), (4, 640), 100, 'move_flat1'); move((64, 0), (39, 640), 100, 'move_flat2'); move((64, 0), (41, 640), 100, 'move_flat3'); move((64, 0), (0, 640), 100, 'move_perp'); move((64, 0), (-64, 32), 100, 'move_back')
f.ask('shpix', [o for i in range(4) for o in (lambda w, i=i: v(w(i)) + ['GC[0]'], lambda w, i=i: [Y] + v(w(i)) + ['GC[0]'])], pre=lambda w: v(w(4), w(5)) + ['SFVTL[0]'] + v(w(0), 100) + ['SHPIX[ ]'] + v(w(1), -100) + ['SHPIX[ ]'] + v(w(2), 1) + ['SHPIX[ ]', X] + v(w(3), 77) + ['SHPIX[ ]'], work=[(0, 0), (64, 0), (0, 64), (9, 9), (0, 0), (64, 128)])
# SDPVTL
f.ask('sdpvtl', [lambda w: v(w(1), 200) + ['SCFS[ ]'] + v(w(0), w(1)) + ['SDPVTL[0]', 'GPV[ ]', X, 'POP[ ]'], lambda w: v(w(0), w(1)) + ['SDPVTL[0]', 'GPV[ ]', X, 'SWAP[ ]', 'POP[ ]'], lambda w: v(w(0), w(1)) + ['SDPVTL[0]'] + v(w(2)) + ['GC[1]'], lambda w: v(w(0), w(1)) + ['SDPVTL[0]'] + v(w(2)) + ['GC[0]'], lambda w: v(w(0), w(1)) + ['SDPVTL[1]'] + v(w(2)) + ['GC[1]'], lambda w: v(w(0), w(1)) + ['SDPVTL[1]'] + v(w(2)) + ['GC[0]'], lambda w: v(w(0), w(1)) + ['SDPVTL[1]'] + v(w(2), w(0)) + ['MD[1]']], work=[(0, 0), (64, 64), (100, 30)])
# --- 4 动点的
def one(name, pre, pts, look, more=()):
    f.ask(name, [lambda w, i=i: v(w(i)) + ['GC[0]'] for i in look] + list(more), pre=pre, work=[(x, 9 * i) if isinstance(x, int) else x for i, x in enumerate(pts)])
one('mdap', lambda w: v(w(0)) + ['MDAP[1]'] + v(w(1)) + ['MDAP[0]'] + v(w(2)) + ['MDAP[1]'], [37, 37, -37, 5], [0, 1, 2, 3])
one('miap_cutin', lambda w: v(w(0), 3) + ['MIAP[1]'] + v(w(1), 3) + ['MIAP[1]'] + v(w(2), 3) + ['MIAP[1]'] + v(w(3), 3) + ['MIAP[0]'] + v(w(4), 3) + ['MIAP[1]'] + v(w(5), 2) + ['MIAP[1]'], [167, 168, 169, 169, 32, 60], range(6))
for a in range(32):
    op = 'MDRP[%s]' % format(a, '05b')
    one('mdrp_%02d' % a, lambda w, op=op: [x for i in range(8) for x in v(w(0)) + ['SRP0[ ]'] + v(w(i + 1)) + [op]], [10, 20, 45, 80, 210, 0, -25, -60, -200], range(1, 9))
f.ask('mdrp_after', [lambda w: v(w(1)) + ['ALIGNRP[ ]'] + v(w(1)) + ['GC[0]']], pre=lambda w: v(w(0)) + ['SRP0[ ]'] + v(w(2)) + ['MDRP[10000]'], work=[(10, 0), (20, 9), (300, 18), (7, 27)])
for a in range(32):
    op = 'MIRP[%s]' % format(a, '05b')
    cases = [(75, 1), (105, 3), (68, 4), (68, 5), (200, 6), (20, 15), (-75, 1), (-70, 2), (3, 15), (0, 1)]
    one('mirp_%02d' % a, lambda w, op=op, cases=cases: [x for i, (d, c) in enumerate(cases) for x in v(w(0)) + ['SRP0[ ]'] + v(w(i + 1), c) + [op]], [10] + [10 + d for d, _ in cases], range(1, 11))
one('mirp_noflip', lambda w: ['FLIPOFF[ ]'] + v(w(0)) + ['SRP0[ ]'] + v(w(1), 1) + ['MIRP[00101]'] + v(w(0)) + ['SRP0[ ]'] + v(w(2), 1) + ['MIRP[01001]'] + v(w(0)) + ['SRP0[ ]'] + v(w(3), 1) + ['MIRP[00001]', 'FLIPON[ ]'], [10, -65, -65, -65], range(1, 4))
one('single', lambda w: v(100) + ['SSW[ ]'] + v(20) + ['SSWCI[ ]'] + [x for i in range(1, 7) for x in v(w(0)) + ['SRP0[ ]'] + v(w(i)) + ['MDRP[00000]']] + [x for i, c in ((7, 1), (8, 3), (9, 6)) for x in v(w(0)) + ['SRP0[ ]'] + v(w(i), c) + ['MIRP[00000]']], [0, 80, 81, 119, 120, 121, -90, 85, 101, 110], range(1, 10))
one('mindist', lambda w: v(100) + ['SMD[ ]'] + [x for i in range(1, 5) for x in v(w(0)) + ['SRP0[ ]'] + v(w(i)) + ['MDRP[01000]']] + v(-20) + ['SMD[ ]'] + [x for i in range(5, 7) for x in v(w(0)) + ['SRP0[ ]'] + v(w(i)) + ['MDRP[01000]']], [0, 50, -50, 0, 120, 5, -5], range(1, 7))
one('msirp', lambda w: v(w(0)) + ['SRP0[ ]'] + v(w(1), 100) + ['MSIRP[0]'] + v(w(2), -37) + ['MSIRP[1]'] + v(w(3), 10) + ['MSIRP[0]'], [10, 20, 30, 40], range(4), [lambda w: v(w(4)) + ['MDAP[0]']  + v(w(4)) + ['GC[0]']])
# IP
def ip(name, a, b, na, nb, ps, zone=None):
    one(name, lambda w: v(w(0), na) + ['SCFS[ ]'] + v(w(1), nb) + ['SCFS[ ]'] + v(w(0)) + ['SRP1[ ]'] + v(w(1)) + ['SRP2[ ]'] + v(*[w(2 + i) for i in range(len(ps))]) + v(len(ps)) + ['SLOOP[ ]', 'IP[ ]'], [a, b] + ps, range(2, 2 + len(ps)))
PS = [0, 1, 10, 33, 50, 77, 100, 101, 150, -1, -20, 333]
ip('ip_a', 0, 100, 10, 130, PS); ip('ip_b', 100, 0, 130, 10, PS); ip('ip_c', 0, 100, 64, 64, PS); ip('ip_d', 50, 50, 64, 128, PS); ip('ip_e', 0, 97, -5, 128, PS); ip('ip_f', 13, 290, 0, 320, PS)
# IUP：一圈里碰过两点、一点、三点
def iup(name, pts, moved, axis=X):
    op = 'IUP[1]' if axis == X else 'IUP[0]'
    n = len(pts)
    f.ask(name, [lambda w, i=i: [axis] + v(w(i)) + ['GC[0]'] for i in range(n)], pre=lambda w: [axis] + [x for i, to in moved for x in v(w(i), to) + ['SCFS[ ]']] + [op], work=[(x, 9 * i) if axis == X else (9 * i, x) for i, x in enumerate(pts)])
P1 = [0, 10, 33, 50, 77, 100, 150, 77, 50, 33, 10, -20]
iup('iup_two', P1, [(0, 10), (5, 130)]); iup('iup_one', P1, [(3, 70)]); iup('iup_none', P1, []); iup('iup_three', P1, [(0, -7), (6, 200), (8, 64)])
iup('iup_same', [50, 10, 50, 90, 50, 50, 30], [(0, 64), (2, 128)]); iup('iup_y', P1, [(0, 10), (5, 130)], Y); iup('iup_shrink', P1, [(0, 10), (5, 10)]); iup('iup_cross', P1, [(0, 100), (5, 0)])
iup('iup_big', [0, 333, 777, 1000, 1500, 2047, 1234, 555, 17], [(0, 64), (5, 1983)])
f.ask('iup_untouch', [lambda w, i=i: v(w(i)) + ['GC[0]'] for i in range(6)], pre=lambda w: v(w(0), 20) + ['SCFS[ ]'] + v(w(3), 200) + ['SCFS[ ]'] + v(w(3)) + ['UTP[ ]', 'IUP[1]'], work=[(0, 0), (50, 9), (80, 18), (100, 27), (60, 36), (-9, 45)])
f.ask('iup_shpix', [lambda w, i=i: v(w(i)) + ['GC[0]'] for i in range(6)], pre=lambda w: v(w(0), 20) + ['SHPIX[ ]'] + [Y] + v(w(3), 64) + ['SHPIX[ ]', X, 'IUP[1]'], work=[(0, 0), (50, 9), (80, 18), (100, 27), (60, 36), (-9, 45)])
# SHP SHC SHZ
two = [[(0, 0), (50, 9), (100, 18)], [(200, 0), (250, 9), (300, 18)], [(400, 0), (450, 9), (500, 18)]]
def sh(name, code):
    f.ask(name, [lambda w, i=i: v(w(i)) + ['GC[0]'] for i in range(9)], pre=lambda w: v(w(4), 283) + ['SCFS[ ]'] + v(w(4)) + ['SRP1[ ]'] + v(w(4)) + ['SRP2[ ]'] + code(w), work=two)
sh('shp', lambda w: v(w(0), w(7), 2) + ['SLOOP[ ]', 'SHP[0]'] + v(w(8)) + ['SHP[1]'])
sh('shc', lambda w: v(1) + ['SHC[0]']); sh('shc_own', lambda w: v(2) + ['SHC[0]']); sh('shz', lambda w: v(1) + ['SHZ[0]'])
sh('shc_iup', lambda w: v(3) + ['SHC[0]'] + v(w(6), 480) + ['SCFS[ ]', 'IUP[1]']); sh('shz_iup', lambda w: v(1) + ['SHZ[0]'] + v(w(6), 480) + ['SCFS[ ]', 'IUP[1]']); sh('shp_iup', lambda w: v(w(7)) + ['SHP[0]'] + v(w(6), 480) + ['SCFS[ ]', 'IUP[1]'])
one('alignrp', lambda w: v(w(0), 77) + ['SCFS[ ]'] + v(w(0)) + ['SRP0[ ]'] + v(w(1), w(2), 2) + ['SLOOP[ ]', 'ALIGNRP[ ]'], [10, 20, 30, 40], range(4))
one('alignpts', lambda w: v(w(0), w(1)) + ['ALIGNPTS[ ]'] + v(w(2), w(3)) + ['ALIGNPTS[ ]'], [10, 21, -10, -21], range(4))
def isect(name, a0, a1, b0, b1):
    f.ask(name, [lambda w: v(w(0)) + ['GC[0]'], lambda w: [Y] + v(w(0)) + ['GC[0]']], pre=lambda w: v(w(0), w(1), w(2), w(3), w(4)) + ['ISECT[ ]'], work=[(5, 7), a0, a1, b0, b1])
isect('isect_a', (0, 0), (100, 100), (0, 77), (100, 0)); isect('isect_b', (0, 0), (333, 100), (50, 200), (77, -100)); isect('isect_par', (0, 0), (100, 0), (0, 51), (100, 51)); isect('isect_near', (0, 0), (1000, 10), (0, 51), (1000, 52)); isect('isect_near2', (0, 0), (1000, 10), (0, 51), (1000, 20)); isect('isect_near3', (0, 0), (1000, 100), (0, 51), (1000, 20))
# DELTA：16 像素，底 9，差 7
f.ask('deltap', [lambda w, i=i: v(w(i)) + ['GC[0]'] for i in range(16)], pre=lambda w: [x for i in range(16) for x in v(7 * 16 + i, w(i), 1) + ['DELTAP1[ ]']], work=[(0, 9 * i) for i in range(16)])
f.ask('deltap_b', [lambda w, i=i: v(w(i)) + ['GC[0]'] for i in range(8)], pre=lambda w: v(6 * 16 + 15, w(0), 8 * 16 + 15, w(1), 2) + ['DELTAP1[ ]'] + v(10) + ['SDB[ ]'] + v(6 * 16 + 15, w(2), 1) + ['DELTAP1[ ]'] + v(9) + ['SDB[ ]'] + v(0) + ['SDS[ ]'] + v(7 * 16 + 15, w(3), 1) + ['DELTAP1[ ]'] + v(6) + ['SDS[ ]'] + v(7 * 16 + 15, w(4), 1) + ['DELTAP1[ ]'] + v(0) + ['SDB[ ]'] + v(15, w(5), 1) + ['DELTAP2[ ]'] + v(3) + ['SDS[ ]'] + v(0 * 16 + 15, w(6), 0 * 16 + 14, w(6), 2) + ['DELTAP2[ ]'] + v(9) + ['SDB[ ]'], work=[(0, 9 * i) for i in range(8)])
f.ask('deltac', [v(7 * 16 + i, 3, 1) + ['DELTAC1[ ]'] + v(3) + ['RCVT[ ]'] for i in (0, 7, 8, 15)])
# --- 5 暮光区
Z0 = v(0) + ['SZPS[ ]']
def tw(name, code, outs):
    f.ask(name, [Z0 + o for o in outs], pre=code)
tw('tw_empty', [], [v(1) + ['GC[0]'], v(1) + ['GC[1]']])
tw('tw_miap', Z0 + v(1, 3) + ['MIAP[0]'] + v(2, 3) + ['MIAP[1]'] + v(3, 16) + ['MIAP[1]'] + v(1) + ['SZPS[ ]'], [v(i) + [g] for i in (1, 2, 3) for g in ('GC[0]', 'GC[1]')])
tw('tw_msirp', Z0 + v(1, 3) + ['MIAP[0]'] + v(1) + ['SRP0[ ]'] + v(2, 50) + ['MSIRP[0]'] + v(1) + ['MDAP[1]'] + v(3, 50) + ['MSIRP[0]'], [v(i) + [g] for i in (2, 3) for g in ('GC[0]', 'GC[1]')])
for a in (0, 4, 12, 8, 13):
    tw('tw_mirp_%02d' % a, Z0 + v(1, 3) + ['MIAP[0]'] + v(1) + ['MDAP[1]'] + v(1) + ['SRP0[ ]'] + v(2, 1) + ['MIRP[%s]' % format(a, '05b')] + v(1) + ['SRP0[ ]'] + v(3, 15) + ['MIRP[%s]' % format(a, '05b')] + v(1) + ['SRP0[ ]'] + v(4, 2) + ['MIRP[%s]' % format(a, '05b')], [v(i) + [g] for i in (2, 3, 4) for g in ('GC[0]', 'GC[1]')])
tw('tw_scfs', Z0 + v(1, 111) + ['SCFS[ ]'] + v(2, 3) + ['MIAP[0]'] + v(2, 222) + ['SCFS[ ]'], [v(i) + [g] for i in (1, 2) for g in ('GC[0]', 'GC[1]')])
tw('tw_diag', v(11585, 11585) + ['SPVFS[ ]', X] + Z0 + v(11585, 11585) + ['SPVFS[ ]'] + v(1, 3) + ['MIAP[0]'], [v(1) + ['GC[0]'], [Y] + v(1) + ['GC[0]'], v(1) + ['GC[1]'], [Y] + v(1) + ['GC[1]']])
# 暮光区的参考点、字形区的点
f.ask('tw_mdrp', [lambda w, i=i: v(w(i)) + ['GC[0]'] for i in range(3)], pre=lambda w: Z0 + v(1, 3) + ['MIAP[0]'] + v(1, 130) + ['SCFS[ ]'] + v(0) + ['SZP0[ ]'] + v(1) + ['SZP1[ ]'] + v(1) + ['SRP0[ ]'] + v(w(0)) + ['MDRP[00000]'] + v(1) + ['SRP0[ ]'] + v(w(1)) + ['MDRP[00100]'] + v(1) + ['SRP0[ ]'] + v(w(2), 1) + ['MIRP[00100]'], work=[(140, 0), (177, 9), (300, 18)])
f.ask('tw_ip', [lambda w, i=i: v(w(i)) + ['GC[0]'] for i in range(4)], pre=lambda w: Z0 + v(1, 0) + ['MIAP[0]'] + v(2, 3) + ['MIAP[0]'] + v(1, 10) + ['SCFS[ ]'] + v(2, 128) + ['SCFS[ ]'] + v(0) + ['SZP0[ ]'] + v(0) + ['SZP1[ ]'] + v(1) + ['SZP2[ ]'] + v(1) + ['SRP1[ ]'] + v(2) + ['SRP2[ ]'] + v(*[w(i) for i in range(4)]) + v(4) + ['SLOOP[ ]', 'IP[ ]'], work=[(-20, 0), (33, 9), (50, 18), (150, 27)])
f.ask('tw_set', [Z0 + v(9) + ['GC[0]']], pre=Z0 + v(9, 555) + ['SCFS[ ]'])
f.ask('tw_get', [Z0 + v(9) + ['GC[0]']])
# --- 6 幻影点：左边空 37、宽 333
f.ask('phantom', [lambda w, i=i, g=g, a=a: [a] + v(w(1 + i)) + [g] for i in range(4) for g in ('GC[0]', 'GC[1]') for a in (X, Y)], work=[(0, 0)], advance=333)
f.metrics['phantom'] = (333, 37)
f.add_points('ph_move', [[(0, 0), (0, 300), (300, 300), (300, 0)]], v(4, 64) + ['SCFS[ ]'] + v(5, 700) + ['SCFS[ ]'], 500, 0)
f.add_points('ph_plain', [[(0, 0), (0, 300), (300, 300), (300, 0)]], ['SVTCA[1]'], 500, 20)
f.add_points('ph_none', [[(0, 0), (0, 300), (300, 300), (300, 0)]], [], 500, 20)
f.add_points('ph_33', [[(0, 0), (0, 300), (300, 300), (300, 0)]], v(5, 97) + ['SCFS[ ]'], 500, 0)
# --- 7 宽和点阵里看 GETINFO
for s in range(1, 15):
    f.add_points('w%d' % s, [[(0, 0), (0, 64), (64, 64), (64, 0)]], [X] + v(5, 1 << s) + ['GETINFO[ ]'] + v(0) + ['NEQ[ ]'] + v(8192) + ['MUL[ ]'] + v(64) + ['ADD[ ]', 'SCFS[ ]'], 512)
f.add_points('wver', [[(0, 0), (0, 64), (64, 64), (64, 0)]], [X] + v(5, 1) + ['GETINFO[ ]'] + v(4096) + ['MUL[ ]', 'SCFS[ ]'], 512)
f.add_points('wppem', [[(0, 0), (0, 64), (64, 64), (64, 0)]], [X] + v(5) + ['MPPEM[ ]'] + v(4096) + ['MUL[ ]', 'SCFS[ ]'], 512)
code, conts = [Y], []
for k in range(14):
    conts.append([(128 * k, 0), (128 * k, 64), (128 * k + 64, 64), (128 * k + 64, 0)])
    code += v(4) + ['SLOOP[ ]'] + v(*range(4 * k, 4 * k + 4)) + v(1 << (k + 1)) + ['GETINFO[ ]'] + v(0) + ['NEQ[ ]'] + v(16384) + ['MUL[ ]', 'SHPIX[ ]']
for k in range(10):
    conts.append([(128 * k, 640), (128 * k, 704), (128 * k + 64, 704), (128 * k + 64, 640)])
    code += v(4) + ['SLOOP[ ]'] + v(*range(56 + 4 * k, 60 + 4 * k)) + v(1) + ['GETINFO[ ]'] + v(33 + k) + ['EQ[ ]'] + v(16384) + ['MUL[ ]', 'SHPIX[ ]']
f.add_points('bits', conts, code, 2048)
# --- 8 出错的
SQ = [[(0, 0), (0, 300), (300, 300), (300, 0)]]
mark = [X] + v(2, 555) + ['SCFS[ ]'] + v(3, 555) + ['SCFS[ ]']
def bad(name, code, tail=mark):
    f.add_points('bad_' + name, SQ, mark + code + v(1, 77) + ['SCFS[ ]'], 512)
bad('none', []); bad('underflow', ['POP[ ]']); bad('underflow_add', ['ADD[ ]']); bad('point', v(200, 5) + ['SCFS[ ]']); bad('point_gc', v(200) + ['GC[0]', 'POP[ ]']); bad('cvt_read', v(999) + ['RCVT[ ]', 'POP[ ]']); bad('cvt_write', v(999, 5) + ['WCVTP[ ]']); bad('storage_read', v(999) + ['RS[ ]', 'POP[ ]']); bad('storage_write', v(999, 5) + ['WS[ ]']); bad('call', v(20) + ['CALL[ ]']); bad('div0', v(5, 0) + ['DIV[ ]', 'POP[ ]']); bad('sloop0', v(0) + ['SLOOP[ ]']); bad('sloopneg', v(-1) + ['SLOOP[ ]']); bad('zone', v(2) + ['SZPS[ ]']); bad('mindex0', v(5, 6, 0) + ['MINDEX[ ]', 'POP[ ]', 'POP[ ]']); bad('eif', ['EIF[ ]']); bad('endf', ['ENDF[ ]']); bad('left', v(1, 2, 3)); bad('shc', v(9) + ['SHC[0]']); bad('jump_out', v(500) + ['JMPR[ ]'])
bad('if_open', v(0) + ['IF[ ]'])
bad('fdef', v(9) + ['FDEF[ ]', 'ENDF[ ]'])
bad('mirp_cvt', v(1, 999) + ['MIRP[00000]'])
bad('phantom', v(7, 5) + ['SCFS[ ]']); bad('phantom8', v(8, 5) + ['SCFS[ ]'])
def rawbad(name, b):
    a, z = bytes(prog(mark).getBytecode()), bytes(prog(v(1, 77) + ['SCFS[ ]']).getBytecode())
    f.add_points('bad_' + name, SQ, a + b + z, 512)
rawbad('op28', b'\x28'); rawbad('op7b', b'\x7b'); rawbad('op83', b'\x83'); rawbad('op8f', b'\x8f'); rawbad('op91', b'\x91'); rawbad('op92', b'\x92'); rawbad('opa0', b'\xa0'); rawbad('idef', b'\xb0\xa1\x89\x2d\xa1')
f.add_points('bad_push_cut', SQ, bytes(prog(mark).getBytecode()) + b'\xb7\x01', 512)
# --- 9 复合字形
f.add_points('base', [[(0, 0), (0, 100), (101, 100), (101, 0)]], [X] + v(2, 150) + ['SCFS[ ]'] + v(3, 150) + ['SCFS[ ]'] + v(5, 192) + ['SCFS[ ]'], 171, 0)
A, XY, RND, SC, MORE, XYS, INS, OWN, SCOFF, UNOFF = 1, 2, 4, 8, 0x20, 0x40, 0x100, 0x200, 0x800, 0x1000
f.composite('comp', [('base', 0, 0, A | XY, {}), ('base', 33, 97, A | XY, {}), ('base', 95, 197, A | XY | RND, {})], advance=700)
f.composite('comp_own', [('base', 0, 0, A | XY | OWN, {}), ('base', 33, 97, A | XY, {})], advance=700)
f.composite('comp_ins', [('base', 0, 0, A | XY, {}), ('base', 33, 97, A | XY, {})], [X] + v(4) + ['GC[1]'] + v(1) + ['SWAP[ ]', 'SCFS[ ]'] + v(5, 500) + ['SCFS[ ]'] + v(6) + ['SRP0[ ]'] + v(7) + ['MDRP[00000]'] + v(9, 640) + ['SCFS[ ]'], advance=700)
f.composite('comp_scale', [('base', 0, 0, A | XY | SC, {'transform': [[0.5, 0], [0, 0.5]]}), ('base', 33, 97, A | XY | SC, {'transform': [[1.5, 0], [0, 1.5]]}), ('base', 33, 97, A | XY | SC | SCOFF, {'transform': [[1.5, 0], [0, 1.5]]})], advance=700)
# 按点对
f.composite('comp_match', [('base', 0, 0, A | XY, {}), ('base', 0, 0, A, {'firstPt': 2, 'secondPt': 0})], advance=700)
f.composite('comp_iup', [('base', 0, 0, A | XY, {}), ('base', 33, 97, A | XY, {})], [X] + v(0, 40) + ['SCFS[ ]', 'IUP[1]'], advance=700)
f.composite('comp_deep', [('comp', 11, 300, A | XY, {}), ('base', 0, 0, A | XY, {})], advance=700)
f.build(OUT + '/one.ttf')
# --- 圆整：每 em 2048，看单数坐标落在半格上
g = Font('KNQ Two', upem=2048, cvt=[1, -1, 3, -3, 5, -5, 7, -7, 11, 100, 333, -333, 1023, 2047, -2047, 1639])
C = [(1, 0), (-1, 9), (3, 18), (-3, 27), (5, 36), (-5, 45), (7, 54), (-7, 63), (333, 72), (-333, 81), (1023, 90), (2047, 99), (-2047, 108), (1639, 117), (11, 126)]
g.ask('points', [lambda w, i=i, o=o: v(w(i)) + [o] for i in range(len(C)) for o in ('GC[1]',)], work=C, advance=333)
g.ask('cvts', [v(i) + ['RCVT[ ]'] for i in range(16)])
g.ask('orus', [lambda w, i=i: v(w(0)) + ['SRP0[ ]'] + v(w(i)) + ['MDRP[00000]'] + v(w(i)) + ['GC[0]'] for i in range(1, 15)], work=C)
g.ask('phantom', [lambda w, i=i, o=o: v(w(1 + i)) + [o] for i in range(2) for o in ('GC[0]', 'GC[1]')], work=[(0, 0)], advance=333)
g.metrics['phantom'] = (333, 37)
g.ask('wcvtf', [v(0, x) + ['WCVTF[ ]'] + v(0) + ['RCVT[ ]'] for x in (1, -1, 3, -3, 5, -5, 77, -77, 333, -333)])
for i in range(1, 41):
    g.add_points('adv%d' % i, [[(0, 0), (0, 300), (300, 300), (300, 0)]], ['SVTCA[1]'], i * 37, 0)
g.build(OUT + '/two.ttf')


# ---- 怎么涂：棍子、三角、圈、十字、弯笔，再加 SCANCTRL、SCANTYPE 各种值
R = random.Random(20261223)


def stick(x0, y0, x1, y1, w):
    """一根粗 w 的棍，顺时针"""
    d = math.hypot(x1 - x0, y1 - y0) or 1
    nx, ny = -(y1 - y0) / d * w / 2, (x1 - x0) / d * w / 2
    p = [(x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)]
    return [(round(a), round(b)) for a, b in p]


def ring(cx, cy, rx, ry, way):
    """二次曲线的椭圆：八个控制点全不在曲线上"""
    k = 1 / math.cos(math.pi / 8)
    at = lambda i: way * (i + .5) * math.pi / 4
    return [(round(cx + rx * k * math.cos(at(i))), round(cy + ry * k * math.sin(at(i)))) for i in range(8)]


r = R.randint
h = Font('KNQ Draw', cvt=[0] * 64, prep=v(0x1ff) + ['SCANCTRL[ ]'] + v(5) + ['SCANTYPE[ ]'])
for i in range(60):
    kind = i % 6
    if kind in (0, 1):
        c, on = [stick(r(0, 450), r(0, 450), r(0, 450), r(0, 450), R.choice((6, 14, 22, 30, 38, 46, 54)))], [[1] * 4]
    elif kind == 2:
        c, on = [[(r(0, 400), r(0, 400)) for _ in range(3)]], [[1] * 3]
    elif kind == 3:
        x, y, a, b = r(150, 250), r(150, 250), r(60, 220), r(60, 220)
        w = R.choice((12, 24, 36, 48))
        c, on = [ring(x, y, a, b, -1), ring(x, y, a - w, b - w, 1)], [[0] * 8] * 2
    elif kind == 4:
        c, on = [stick(r(0, 450), r(0, 450), r(0, 450), r(0, 450), R.choice((14, 30, 46))) for _ in range(2)], [[1] * 4] * 2
        if r(0, 1):
            c[1] = c[1][::-1]
    else:
        x0, y0, x1, y1, x2, y2 = (r(0, 420) for _ in range(6))
        w = R.choice((10, 20, 30, 40, 50))
        c, on = [[(x0, y0), (x1, y1), (x2, y2), (x2 + w, y2), (x1 + w, y1), (x0 + w, y0)]], [[1, 0, 1, 1, 0, 1]]
    h.add_points('r%d' % i, c, v((5, 1, 4, 0, 5, 4)[i % 5 if i % 7 else 5]) + ['SCANTYPE[ ]'], 512, on=[o for k in on for o in k])
tilt = stick(37, 10, 75, 440, 30)
for c in (0, 0x10, 0x0f, 0xff, 0x110, 0x10f, 0x1ff, 0x100, 0x200, 0x2ff, 0x400, 0x4ff, 0x900, 0x90f, 0x910, 0x9ff, 0x1100, 0x11ff, 0x2100, 0x21ff, 0x300, 0x500, 0x1000, 0x800):
    h.add_points('c%x' % c, [tilt], v(c) + ['SCANCTRL[ ]'] + v(0) + ['SCANTYPE[ ]'])
for name, p in dict(bar=[(34, 0), (34, 448), (86, 448), (86, 0)], flat=[(0, 34), (0, 86), (448, 86), (448, 34)], dot=[(34, 34), (34, 86), (86, 86), (86, 34)], hair=[(100, 0), (100, 448)], low=[(34, 40), (34, 300), (50, 300), (50, 40)]).items():
    for t in range(8):
        h.add_points('%s%d' % (name, t), [p], v(t) + ['SCANTYPE[ ]'])
h.add_points('tall', [[(10, -400), (10, 1100), (300, 1100), (300, -400)]], [])
h.add_points('wide', [[(-300, 100), (-300, 200), (900, 200), (900, 100)]], [])
h.build(OUT + '/draw.ttf')

ASK = r'''/* SPDX-License-Identifier: MIT
 * make.py 写出来的：拿自己造的字体问真 Windows 的 GDI 怎么跑微调程序、怎么涂。 */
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
/* 题目的名字、字形号、格式、多少字节、GLYPHMETRICS、数据：每个字节两位十六进制，点阵凑整的字节也在 */
static void one(const char *tag, unsigned g, UINT format, const MAT2 *m)
{
    static BYTE b[65536];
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
int main(void)
{
    static const MAT2 same = {{0, 1}, {0, 0}, {0, 0}, {0, 1}}, turn = {{0, 0}, {0, 1}, {0, -1}, {0, 0}}, flip = {{0, 1}, {0, 0}, {0, 0}, {0, -1}}, lean = {{0, 1}, {0, 0}, {0x4000, 0}, {0, 1}}, half = {{0x8000, 0}, {0, 0}, {0, 0}, {0x8000, 0}};
    static const int sizes[] = {9, 11, 13, 15, 16, 23, 31};
    char tag[16];
    DWORD n;
    unsigned g, k;
    dc = CreateCompatibleDC(NULL);
    AddFontMemResourceEx((void *)font_one, sizeof font_one, NULL, &n);
    AddFontMemResourceEx((void *)font_two, sizeof font_two, NULL, &n);
    AddFontMemResourceEx((void *)font_draw, sizeof font_draw, NULL, &n);
    use("KNQ One", -16, 0, 400, 0);
    for (g = 0; g < ONE; g++) one("one", order_one[g], GGO_NATIVE, &same);
    for (k = 0; k < 7; k++) {
        use("KNQ Two", -sizes[k], 0, 400, 0);
        sprintf(tag, "two%d", sizes[k]);
        for (g = 0; g < 7; g++) one(tag, g, GGO_NATIVE, &same);
    }
    use("KNQ Draw", -16, 0, 400, 0);
    for (g = 1; g < DRAW; g++) {
        one("draw16", g, GGO_BITMAP, &same);
        if (g <= 60) one("draw16", g, GGO_GRAY8_BITMAP, &same);
        one("turn16", g, GGO_BITMAP, &turn);
        one("flip16", g, GGO_BITMAP, &flip);
        one("lean16", g, GGO_BITMAP, &lean);
        one("half16", g, GGO_BITMAP, &half);
    }
    use("KNQ Draw", -11, 0, 400, 0);
    for (g = 1; g < DRAW; g++) one("draw11", g, GGO_BITMAP, &same);
    use("KNQ Draw", -16, 0, 700, 0);
    for (g = 1; g <= 60; g++) one("bold16", g, GGO_BITMAP, &same);
    use("KNQ Draw", -60, 0, 700, 0);
    for (g = 1; g <= 60; g++) one("bold60", g, GGO_METRICS, &same);
    use("KNQ Draw", -16, 0, 400, 1);
    for (g = 1; g <= 60; g++) one("slant16", g, GGO_BITMAP, &same);
    use("KNQ Draw", -16, 6, 400, 0);
    for (g = 1; g <= 60; g++) one("narrow16", g, GGO_BITMAP, &same);
    return 0;
}
'''
with open(OUT + '/ask.c', 'w', encoding='utf-8') as out:
    top, rest = ASK.split('static HDC dc;', 1)
    out.write(top)
    for name in ('one', 'two', 'draw'):
        data = open('%s/%s.ttf' % (OUT, name), 'rb').read()
        out.write('static const unsigned char font_%s[] = {%s};\n' % (name, ','.join(map(str, data))))
    # 真 Windows 上一个字形写进控制值、存储区、暮光区的，后面的字形看得到：写了不收拾的几道放最后，别的题才和先后没关系
    late = ['deltac', 'wcvtf', 'store_w', 'store_r', 'tw_set', 'tw_get']
    order = [i for i, g in enumerate(f.order) if g not in late] + [f.order.index(g) for g in late]
    out.write('static const unsigned short order_one[] = {%s};\n' % ','.join(map(str, order)))
    out.write('#define ONE %d\n#define DRAW %d\nstatic HDC dc;' % (len(f.order), len(h.order)) + rest)
