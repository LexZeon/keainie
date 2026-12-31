# SPDX-License-Identifier: MIT
# 一个夹里每个 64 位 dll/exe 的导入（含晚装载），对着运行时查：缺哪个 dll、缺哪个函数、哪个是没做的空壳
import sys,struct,os,glob,re
app,rt,spec=sys.argv[1:4]
def pe(p):
    b=open(p,'rb').read()
    if b[:2]!=b'MZ': return None
    o=struct.unpack_from('<I',b,60)[0]
    if b[o:o+4]!=b'PE\0\0' or struct.unpack_from('<H',b,o+24)[0]!=0x20b: return None
    n,=struct.unpack_from('<H',b,o+6); os_,=struct.unpack_from('<H',b,o+20); secs=[struct.unpack_from('<IIII',b,o+24+os_+40*i+8) for i in range(n)]
    def off(r):
        for vs,va,rs,ra in secs:
            if va<=r<va+max(vs,rs): return ra+r-va
    dirs=[struct.unpack_from('<II',b,o+24+112+8*i) for i in range(16)]
    return b,off,dirs
def s(b,o): return b[o:b.index(b'\0',o)].decode('latin1')
def exports(p):
    r=pe(p)
    if not r: return set()
    b,off,d=r
    if not d[0][0]: return set()
    e=off(d[0][0]); n,=struct.unpack_from('<I',b,e+24); nm=off(struct.unpack_from('<I',b,e+32)[0]) if n else 0
    return {s(b,off(struct.unpack_from('<I',b,nm+4*i)[0])) for i in range(n)}
def imports(p):
    r=pe(p)
    if not r: return
    b,off,d=r
    if d[1][0]:
        o=off(d[1][0])
        while True:
            ilt,_,_,name,iat=struct.unpack_from('<5I',b,o); o+=20
            if not name: break
            yield s(b,off(name)),list(th(b,off,ilt or iat)),False
    if d[13][0]:
        o=off(d[13][0])
        while True:
            a,name,_,iat,nt=struct.unpack_from('<5I',b,o); o+=32
            if not name: break
            yield s(b,off(name)),list(th(b,off,nt)),True
def th(b,off,r):
    o=off(r)
    while True:
        v,=struct.unpack_from('<Q',b,o); o+=8
        if not v: return
        yield f'#{v&0xffff}' if v>>63 else s(b,off(v)+2)
have={os.path.basename(p).lower():p for p in glob.glob(rt+'/*')}; own={os.path.basename(p).lower():p for p in glob.glob(app+'/*')}
ex={}; stubs={}
def stub(dll):
    if dll not in stubs:
        st=set(); base=dll[:-4] if dll.endswith('.dll') else dll
        for d in (base,dll):
            p=f'{spec}/{d}/{base}.spec'
            if os.path.exists(p):
                for l in open(p,errors='replace'):
                    m=re.match(r'\s*(?:@|\d+)\s+stub\s+(?:-\S+\s+)*(\S+)',l)
                    if m: st.add(m[1])
        stubs[dll]=st
    return stubs[dll]
sets={}
for l in open(spec+'/apisetschema/apisetschema.spec',errors='replace'):
    m=re.match(r'apiset\s+(\S+)\s*=\s*(\S*)',l)
    if m: sets[re.sub(r'-\d+$','',m[1].lower().removesuffix('.dll'))]=(m[1].lower(),m[2].lower())
out={}
for n,p in sorted(own.items()):
    if not n.endswith(('.dll','.exe')): continue
    for dll,fs,late in imports(p) or ():
        k=dll.lower()
        if k.startswith(('api-','ext-')):
            key=re.sub(r'-\d+$','',k.removesuffix('.dll')); hit=sets.get(key)
            if not hit or not hit[1]: out.setdefault(('对照表里没有'+('（晚装载）' if late else ''),dll),{}).setdefault('、'.join(fs[:6]),[]).append(n); continue
            k=hit[1]; dll=dll+' → '+k
        if k in own: continue
        if k not in have:
            out.setdefault(('缺 dll'+('（晚装载）' if late else ''),dll),{}).setdefault('、'.join(fs[:6])+(f' 共 {len(fs)}' if len(fs)>6 else ''),[]).append(n); continue
        if k not in ex: ex[k]=exports(have[k])
        for f in fs:
            if f[0]=='#': continue
            if f not in ex[k]: out.setdefault(('缺函数'+('（晚装载）' if late else ''),dll),{}).setdefault(f,[]).append(n)
            elif f in stub(k): out.setdefault(('空壳'+('（晚装载）' if late else ''),dll),{}).setdefault(f,[]).append(n)
for (k,d),v in sorted(out.items()):
    print(k,d)
    for f,ns in sorted(v.items()): print('   ',f,'←','、'.join(ns[:4])+(f' 等 {len(ns)}' if len(ns)>4 else ''))
