# 造一个「DirectWrite 认得的表几乎都有」的小字体，给 broken.c 乱改着喂：broken-font.py <出到哪.ttf> [cmap 第几种格式]
# 有 COLR、CPAL、CBLC、CBDT、sbix、VDMX、meta、kern、gasp、GSUB、GPOS、GDEF，cmap 有 0、4、6、10、12、13 几种格式
import struct, sys, zlib
from fontTools.fontBuilder import FontBuilder
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib.tables.DefaultTable import DefaultTable


def png(w, h, rgb):
    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data))
    row = b'\0' + bytes(rgb) * w
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(row * h, 9)) + chunk(b'IEND', b'')


def box(x0, y0, x1, y1):
    pen = TTGlyphPen(None)
    pen.moveTo((x0, y0)), pen.lineTo((x0, y1)), pen.lineTo((x1, y1)), pen.lineTo((x1, y0)), pen.closePath()
    return pen.glyph()


def dots():  # 只标出框的两个单点
    pen = TTGlyphPen(None)
    pen.moveTo((0, 0)), pen.closePath(), pen.moveTo((1000, 1000)), pen.closePath()
    return pen.glyph()


letters = ['space', 'A', 'B', 'V', 'T', 'o', 'f', 'i', 'f_f_i', 'eacute', 'acutecomb', 'lam', 'alef', 'lam.init', 'heart', 'face', 'layer1', 'layer2']
order = ['.notdef'] + letters
codes = {0x20: 'space', 0x41: 'A', 0x42: 'B', 0x56: 'V', 0x54: 'T', 0x6f: 'o', 0x66: 'f', 0x69: 'i', 0xe9: 'eacute', 0x301: 'acutecomb', 0x644: 'lam',
         0x627: 'alef', 0x2764: 'heart', 0x1F600: 'face'}
fb = FontBuilder(1000, isTTF=True)
fb.setupGlyphOrder(order)
fb.setupCharacterMap(codes)
fb.setupGlyf({name: dots() if name in ('heart', 'face') else TTGlyphPen(None).glyph() if name == 'space' else box(50 + i * 5, 0, 500 + i * 5, 700 - i * 10)
              for i, name in enumerate(order)})
fb.setupHorizontalMetrics({name: (0 if name == 'acutecomb' else 600 + i * 10, 50) for i, name in enumerate(order)})
fb.setupHorizontalHeader(ascent=800, descent=-200)
fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
fb.setupNameTable({'familyName': 'KQbroken', 'styleName': 'Regular', 'uniqueFontIdentifier': 'KQbroken', 'fullName': 'KQbroken', 'version': 'Version 1.0', 'psName': 'KQbroken'})
fb.setupPost()
fb.setupCOLR({'B': [('layer1', 0), ('layer2', 1), ('A', 0xffff)], 'T': [('layer2', 1)]}, version=0)
fb.setupCPAL([[(1, 0, 0, 1), (0, 1, 0, .5)], [(0, 0, 1, 1), (1, 1, 0, 1)]])
addOpenTypeFeaturesFromString(fb.font, '''
languagesystem DFLT dflt; languagesystem latn dflt; languagesystem latn TRK; languagesystem arab dflt;
@up = [A V T];
lookup single { sub A by B; } single;
lookup other { sub V by T; } other;
feature ccmp { sub eacute by o acutecomb; } ccmp;
feature liga { sub f f i by f_f_i; } liga;
feature aalt { sub A from [B V T]; } aalt;
feature calt { sub A' lookup single V A; sub [T o] f' i by i; ignore sub B A'; sub B A' by V; rsub V T' by A; } calt;
feature clig { sub A' lookup single V' lookup other o; } clig;
feature init { script arab; sub lam by lam.init; } init;
feature kern { pos A V -80; pos @up @up -40; pos T o -90; enum pos [f i] A 20; } kern;
feature cpsp { pos A <5 0 10 0>; pos @up <5 0 10 0>; } cpsp;
markClass acutecomb <anchor 250 600> @top;
markClass alef <anchor 200 650> @top;
feature mark { pos base [A V o] <anchor 300 700> mark @top; pos ligature f_f_i <anchor 100 700> mark @top ligComponent <anchor 200 700> mark @top ligComponent <anchor 300 700> mark @top; } mark;
feature mkmk { pos mark acutecomb <anchor 250 900> mark @top; } mkmk;
feature curs { script arab; pos cursive lam <anchor 0 100> <anchor 500 120>; pos cursive lam.init <anchor 10 100> <anchor 520 130>; } curs;
table GDEF { GlyphClassDef [A B V T o], [f_f_i], [acutecomb alef], ; LigatureCaretByPos f_f_i 200 400; } GDEF;
''')


def raw(tag, data):
    table = DefaultTable(tag)
    table.data = data
    fb.font[tag] = table


count = len(order)
f0 = struct.pack('>HHH', 0, 262, 0) + bytes((order.index(codes[c]) if c in codes else 0) for c in range(256))
f4 = struct.pack('>HHHHHHH', 4, 16 + 8 * 3, 0, 6, 4, 1, 2) + struct.pack('>HHH', 0x42, 0x69, 0xffff) + b'\0\0' + struct.pack('>HHH', 0x41, 0x66, 0xffff) \
    + struct.pack('>HHH', (2 - 0x41) & 0xffff, 0, 1) + struct.pack('>HHH', 0, 4, 0) + struct.pack('>HHHH', 7, 0, 0, 8)
f6 = struct.pack('>HHHHH', 6, 10 + 2 * 6, 0, 0x41, 6) + struct.pack('>6H', 2, 3, 0, 0, 5, 6)
f10 = struct.pack('>HHIIII', 10, 0, 20 + 2 * 3, 0, 0x1f600, 3) + struct.pack('>3H', 16, 15, 0)
groups = [(code, code, order.index(name)) for code, name in sorted(codes.items())]
f12 = struct.pack('>HHIII', 12, 0, 16 + 12 * len(groups), 0, len(groups)) + b''.join(struct.pack('>III', *g) for g in groups)
f13 = struct.pack('>HHIII', 13, 0, 16 + 12, 0, 1) + struct.pack('>III', 0x20, 0x10ffff, 2)
# 头一个用得上的给谁，看第几个参数：几种格式各出一份
kind = int(sys.argv[2]) if len(sys.argv) > 2 else 12
chosen = {0: f0, 4: f4, 6: f6, 10: f10, 12: f12, 13: f13}[kind]
cmap = struct.pack('>HH', 0, 2) + struct.pack('>HHI', 1, 0, 20) + struct.pack('>HHI', 3, 10 if kind in (10, 12, 13) else 1, 20 + len(f0)) + f0 + chosen
raw('cmap', cmap)


def strike(ppem, pictures):
    body, places, base = b'', [], 4 + 4 * (count + 1)
    for name in order:
        places.append(base + len(body))
        if name in pictures:
            x, y, tag, data = pictures[name]
            body += struct.pack('>hh4s', x, y, tag) + data
            body += b'\0' * (len(body) & 1)
    places.append(base + len(body))
    return struct.pack('>HH', ppem, 72) + struct.pack('>%dI' % (count + 1), *places) + body


strikes = [strike(size, {'heart': (1, 2, b'png ', png(size, size, (230, 0, 0))), 'face': (0, 0, b'dupe', struct.pack('>H', order.index('heart')))}) for size in (10, 24)]
at, places = 8 + 4 * len(strikes), []
for one in strikes:
    places.append(at)
    at += len(one)
raw('sbix', struct.pack('>HHI', 1, 1, len(strikes)) + struct.pack('>%dI' % len(strikes), *places) + b''.join(strikes))

# CBLC：两种大小，一段连着的字形（格式 1、17），图是 PNG
picture = png(12, 12, (0, 200, 0))
glyph = struct.pack('>BBbbB', 12, 12, 0, 10, 12) + struct.pack('>I', len(picture)) + picture
first = order.index('heart')
raw('CBDT', struct.pack('>HH', 3, 0) + glyph * 2)
line = struct.pack('>bbBbbbbbbbbb', 10, -2, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0)
sub = struct.pack('>HHI', first, first + 1, 8) + struct.pack('>HHI', 1, 17, 4) + struct.pack('>3I', 0, len(glyph), 2 * len(glyph))
sizes = b''.join(struct.pack('>IIII', 8 + 48 * 2 + i * len(sub), len(sub), 1, 0) + line * 2 + struct.pack('>HHBBBb', first, first + 1, size, size, 32, 1) for i, size in enumerate((12, 30)))
raw('CBLC', struct.pack('>HHI', 3, 0, 2) + sizes + sub * 2)

group = struct.pack('>HBB', 3, 14, 16) + struct.pack('>HhhHhhHhh', 14, 12, -3, 15, 13, -3, 16, 14, -4)
raw('VDMX', struct.pack('>HHH', 0, 1, 2) + struct.pack('>BBBB', 1, 1, 1, 1) + struct.pack('>BBBB', 0, 0, 0, 0) + struct.pack('>HH', 18, 18) + group)
raw('meta', struct.pack('>IIII', 1, 0, 0, 2) + struct.pack('>4sII', b'dlng', 40, 10) + struct.pack('>4sII', b'slng', 50, 16) + b'Latn, Arab' + b'Latn, Arab, Cyrl')
raw('gasp', struct.pack('>HH', 1, 2) + struct.pack('>HHHH', 8, 2, 0xffff, 15))
pairs = sorted((order.index(a), order.index(b), v) for a, b, v in (('A', 'V', -80), ('V', 'A', -80), ('T', 'o', -90)))
raw('kern', struct.pack('>HH', 0, 1) + struct.pack('>HHH', 0, 14 + 6 * len(pairs), 1) + struct.pack('>HHHH', len(pairs), 12, 1, 6) + b''.join(struct.pack('>HHh', *p) for p in pairs))
fb.font['head'].created = fb.font['head'].modified = 0
fb.font.recalcTimestamp = False
fb.save(sys.argv[1])
# 再写成 C 数组，给 broken.c 用
data = open(sys.argv[1], 'rb').read()
data += b'\0' * (-len(data) % 4)
words = struct.unpack('<%dI' % (len(data) // 4), data)
print('#define FONT_SIZE %d' % len(data))
print('static const DWORD font_bytes[] = {')
for i in range(0, len(words), 8):
    print('    ' + ' '.join('0x%08x,' % w for w in words[i:i + 8]))
print('};')
