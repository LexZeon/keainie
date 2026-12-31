# steps.py <记录>：一行一次接口调用：表、第几格、前几个参数、答什么；挨着重复的并起来
import sys,re
rows=[];pend={}
for l in open(sys.argv[1],encoding='utf-8',errors='replace'):
    m=re.match(r'\[(\w+)\]\s+步 (.+?)\(([^)]*)\)(.*) 第 (\d+) 格 表 (.+?)(?: 要 (\S+))? 从 \+(\w+)',l)
    if m:
        t,fn,args,_,k,tab,iid,frm=m.groups(); a=args.split(', ')
        tab=re.sub(r'!.*?\(\+',' (+',tab)
        rows.append([tab.replace('.dll',''),k,iid or ' '.join(x if len(x)<9 else '*' for x in a[1:5]),'?',1,frm]); pend[t]=(rows[-1],fn); continue
    m=re.match(r'\[(\w+)\]\s+步 (.+?) 答 (\w+)',l)
    if m and m[1] in pend and pend[m[1]][1]==m[2]: pend.pop(m[1])[0][3]=m[3][-8:]
out=[]
for r in rows:
    if out and out[-1][:4]==r[:4]: out[-1][4]+=1
    else: out.append(r)
for r in out: print(f"{r[0]:34} {r[1]:>3} {r[2]:40} -> {r[3]}{'  ×%d'%r[4] if r[4]>1 else ''}  @{r[5]}")
