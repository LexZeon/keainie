# 造一个最小的 sbix 字体（表情那种：字形里头是 PNG，名字表填全，GDI 才收），给 gdipic.c 用；写成 C 数组
import struct,zlib,sys,io
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import newTable
from fontTools.ttLib.tables.DefaultTable import DefaultTable
def png(w,h,rgb):
    def ch(t,d): return struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d))
    row=b'\0'+bytes(rgb)*w
    return b'\x89PNG\r\n\x1a\n'+ch(b'IHDR',struct.pack('>IIBBBBB',w,h,8,2,0,0,0))+ch(b'IDAT',zlib.compress(row*h,9))+ch(b'IEND',b'')
def box(x0,y0,x1,y1):
    p=TTGlyphPen(None); p.moveTo((x0,y0)); p.lineTo((x0,y1)); p.lineTo((x1,y1)); p.lineTo((x1,y0)); p.closePath(); return p.glyph()
order=['.notdef','face','B','heart','twin','space']
fb=FontBuilder(1000,isTTF=True); fb.setupGlyphOrder(order)
fb.setupCharacterMap({0x20:'space',0x42:'B',0x2764:'heart',0x1F600:'face',0x1F601:'twin'})
e=TTGlyphPen(None).glyph()
fb.setupGlyf({'.notdef':box(0,0,300,300),'face':box(100,-100,900,700),'B':box(100,0,500,700),'heart':e,'twin':box(0,-200,1000,800),'space':e})
fb.setupHorizontalMetrics({'.notdef':(400,0),'face':(1250,100),'B':(600,100),'heart':(1000,0),'twin':(1250,0),'space':(300,0)})
fb.setupHorizontalHeader(ascent=800,descent=-200); fb.setupOS2(sTypoAscender=800,sTypoDescender=-200,usWinAscent=800,usWinDescent=200)
fb.setupNameTable({'familyName':'KQpic','styleName':'Regular','uniqueFontIdentifier':'KQpic','fullName':'KQpic','version':'Version 1.0','psName':'KQpic'}); fb.setupPost()
def strike(ppem,ppi,glyphs):
    n=len(order); body=b''; offs=[]
    base=4+4*(n+1)
    for k in range(n):
        offs.append(base+len(body)); g=glyphs.get(order[k])
        if g:
            x,y,t,d=g; body+=struct.pack('>hh4s',x,y,t)+d
            if len(body)&1: body+=b'\0'
    offs.append(base+len(body))
    return struct.pack('>HH',ppem,ppi)+struct.pack('>%dI'%(n+1),*offs)+body
s=[strike(20,72,{'face':(0,0,b'png ',png(20,20,(250,200,0))),'heart':(2,3,b'png ',png(10,12,(230,0,0))),'twin':(0,0,b'dupe',struct.pack('>H',1))}),
   strike(40,72,{'face':(0,0,b'png ',png(40,40,(250,200,0))),'heart':(-4,-6,b'png ',png(20,24,(230,0,0)))})]
hdr=struct.pack('>HHI',1,1,len(s)); at=len(hdr)+4*len(s); offs=[]
for x in s: offs.append(at); at+=len(x)
t=DefaultTable('sbix'); t.data=hdr+struct.pack('>%dI'%len(s),*offs)+b''.join(s); fb.font['sbix']=t
fb.font['head'].created=fb.font['head'].modified=0; fb.font.recalcTimestamp=False
b=io.BytesIO(); fb.save(b); b=b.getvalue(); open(sys.argv[1],'wb').write(b)
b+=b'\0'*(-len(b)%4); w=struct.unpack('<%dI'%(len(b)//4),b)
print('#define PIC_SIZE %d'%len(b)); print('static const DWORD pic_bytes[] = {')
for i in range(0,len(w),8): print('    '+' '.join('0x%08x,'%x for x in w[i:i+8]))
print('};')
