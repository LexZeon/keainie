# -*- coding: utf-8 -*-
# SPDX-License-Identifier: MIT
# same-build.py <夹甲> <夹乙>：两份编出来的运行时，把 PE 的时间戳、校验和、调试目录里的编号抹平以后还差在哪
import sys,os,struct,collections
a,b=sys.argv[1:3]
def flat(d):
    d=bytearray(d)
    if d[:2]!=b'MZ': return d
    o=struct.unpack_from('<I',d,0x3c)[0]
    if d[o:o+4]!=b'PE\0\0': return d
    n,opt=struct.unpack_from('<H',d,o+6)[0],struct.unpack_from('<H',d,o+20)[0]
    d[o+8:o+12]=b'\0'*4; h=o+24; d[h+64:h+68]=b'\0'*4
    dirs=h+(112 if struct.unpack_from('<H',d,h)[0]==0x20b else 96)
    secs=[struct.unpack_from('<8sIIII',d,h+opt+40*i) for i in range(n)]
    def at(r):
        for s in secs:
            if s[2]<=r<s[2]+max(s[1],s[3]): return r-s[2]+s[4]
    for i in (0,2):  # 导出表、资源表头里的时间
        r,_=struct.unpack_from('<II',d,dirs+8*i); p=at(r) if r else None
        if p: d[p+4:p+8]=b'\0'*4
    r,z=struct.unpack_from('<II',d,dirs+8*6); p=at(r) if r else None
    if p:
        for k in range(z//28):
            e=p+28*k; d[e+4:e+8]=b'\0'*4; sz,_,raw=struct.unpack_from('<III',d,e+16); d[raw:raw+min(sz,24)]=b'\0'*min(sz,24)
    return d
kind=collections.Counter(); left=[]
for r,_,fs in os.walk(a):
    for f in fs:
        p=os.path.join(r,f); q=os.path.join(b,os.path.relpath(p,a))
        if os.path.islink(p) or not os.path.exists(q): continue
        x,y=open(p,'rb').read(),open(q,'rb').read()
        if x==y: kind['一字不差']+=1; continue
        x,y=flat(x),flat(y)
        if x==y: kind['只差时间和编号']+=1
        else:
            n=sum(1 for i,j in zip(x,y) if i!=j) if len(x)==len(y) else -1
            kind['还差']+=1; left.append((n,len(x)-len(y),os.path.relpath(p,a)))
print(dict(kind))
for l in sorted(left)[:12]+sorted(left)[-12:]: print(*l)
