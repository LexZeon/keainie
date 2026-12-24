# SPDX-License-Identifier: MIT
"""造问真 Windows 用的小字体的家什：一个个点、一条条指令摆出来（要 fontTools）。make.py、boxes.py 用"""
import array

from fontTools.fontBuilder import FontBuilder
from fontTools.ttLib import newTable
from fontTools.ttLib.tables import ttProgram
from fontTools.ttLib.tables._g_l_y_f import Glyph, GlyphComponent, GlyphCoordinates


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
