# from.py <日志> <函数>：最后一次叫这个函数时的句柄，顺着复制倒回去找是谁建的
import re,sys
L=open(sys.argv[1],encoding='utf-8',errors='replace').read().split('\n')
q=[i for i,l in enumerate(L) if re.match(r'\[\w+\] (\S+!)?'+sys.argv[2]+r'\(',l)]
if not q: sys.exit('没叫过')
q=q[-1]; print(L[q][:140])
for l in L[q:q+30]:
    if '答' in l or '出 2' in l: print('  ',l[:200])
want=re.search(r'\((\w+), ',L[q])[1]
for i in range(q,-1,-1):
    if re.search(r'出 [03]: '+want+r'( |$)',L[i]):
        j=i
        while '答' not in L[j]: j-=1
        k=j
        while not re.match(r'\[\w+\] \S+\(',L[k]): k-=1
        print('给',want,'：',L[k][:150]); m=re.search(r'NtDuplicateObject\(\w+, (\w+)',L[k])
        if not m:
            for l in L[k:k+14]:
                if '进 ' in l: print('   ',l[:150])
            break
        want=m[1]
