# calls.py <运行时的 x86_64-windows> <日志> <停在哪个字> <几条> [跳过的末尾几条]
# 把 kernel32、ucrtbase 里的地址换成函数名，列同一条线程在那以前叫过什么
import re,subprocess,sys
W=sys.argv.pop(1).rstrip('/')+'/'
def table(d):
    o=subprocess.run(['x86_64-w64-mingw32-objdump','-p',W+d],capture_output=True,text=True).stdout; ex={}; names={}
    for l in o.split('\n'):
        m=re.match(r'\s+\[\s*(\d+)\]\s+\+base\[\s*(\d+)\]\s+([0-9a-f]+)\s+(Export RVA|Forwarder)',l)
        if m: ex[int(m[1])]=int(m[3],16)
        m=re.match(r'\s+\[\s*(\d+)\]\s+(?:\+base\[\s*\d+\]\s+)?(?:[0-9a-f]+\s+)?(\w+)$',l)
        if m: names.setdefault(int(m[1]),m[2])
    return {v:names.get(k,'?') for k,v in ex.items()}
T={d:table(d) for d in ('kernel32.dll','ucrtbase.dll')}
L=open(sys.argv[1],encoding='utf-8',errors='replace').read().split('\n')
n=[i for i,l in enumerate(L) if sys.argv[2] in l][0]; out=[]; t=re.match(r'\[(\w+)\]',L[n])[1]
for l in L[:n]:
    if not l.startswith('['+t+']   '): continue
    for d in T:
        m=re.search(re.escape(d)+r'\+([0-9a-f]+)',l)
        if m: l=l.replace(m[0],T[d].get(int(m[1],16),m[0]))
    if not re.search('HeapAlloc|HeapFree|SRW|ThreadId|GetLastError|SetLastError',l): out.append(l)
k=int(sys.argv[4]) if len(sys.argv)>4 else 0; out=out[:-k] if k else out
print('\n'.join(x[:160] for x in out[-int(sys.argv[3]):]))
