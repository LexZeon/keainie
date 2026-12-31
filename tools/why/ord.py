# SPDX-License-Identifier: MIT
# 按编号找导出函数在模块里的位置：ord.py <dll> <编号…>
import struct,sys
b=open(sys.argv[1],'rb').read(); pe=struct.unpack_from('<I',b,60)[0]; n=struct.unpack_from('<H',b,pe+6)[0]; o=struct.unpack_from('<H',b,pe+20)[0]
secs=[struct.unpack_from('<8sIIII',b,pe+24+o+40*i) for i in range(n)]
f=lambda r:next(r-s[2]+s[4] for s in secs if s[2]<=r<s[2]+max(s[1],s[3]))
e=f(struct.unpack_from('<I',b,pe+24+112)[0]); base,nf,nn,af,an,ao=struct.unpack_from('<IIIIII',b,e+16)
for x in sys.argv[2:]: print('%x'%struct.unpack_from('<I',b,f(af)+4*(int(x)-base))[0])
