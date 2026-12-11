# 扫 32 位 PE（MIT，B51）：找出用要求 16 字节对齐的 SSE 指令访问栈（%esp/%ebp），开头却没有把 %esp 对齐到 16 字节的函数。
# Windows 32 位只保证栈 4 字节对齐，这样的函数被 MSVC 编的程序调用时，在真 x86 上会出错（Rosetta 下不会，见 docs/research/stack-alignment.md）。
# 要带符号的构建产物（构建目录里的 DLL；发布包里的去掉了符号）。用法：
#   python3 -I stack-align-scan.py <i686-w64-mingw32-objdump> <dll 或 exe>…
# 只看直接用 %esp/%ebp 寻址的指令；先把栈地址放进别的寄存器再访问的看不到。
import re, subprocess, sys, pathlib
objdump = sys.argv[1]
files = sys.argv[2:]
# 不要求对齐的（标量、显式不对齐、只读写 8 字节的）
UNALIGNED_OK = {"movups", "movupd", "movdqu", "lddqu", "movss", "movsd", "movlps", "movhps", "movlpd", "movhpd", "movq", "movd",
                "addss", "addsd", "subss", "subsd", "mulss", "mulsd", "divss", "divsd", "sqrtss", "sqrtsd", "minss", "minsd",
                "maxss", "maxsd", "comiss", "comisd", "ucomiss", "ucomisd", "cvtss2sd", "cvtsd2ss", "cvtsi2ss", "cvtsi2sd",
                "cvttss2si", "cvttsd2si", "cvtss2si", "cvtsd2si", "rcpss", "rsqrtss", "roundss", "roundsd", "cmpss", "cmpsd",
                "pinsrw", "pextrw", "pinsrd", "pextrd", "pinsrb", "pextrb", "movntss", "movntsd", "cvtsi2sdl", "cvtsi2ssl",
                "cvtps2pd", "cvtdq2pd", "cvtpi2ps", "cvtpi2pd", "movddup", "pmovzxbw", "pmovsxbw", "pmovzxwd", "pmovsxwd",
                "pmovzxdq", "pmovsxdq", "pmovzxbd", "pmovsxbd", "unpcklps"}
SSE_ALIGNED = re.compile(r"^(movaps|movapd|movdqa|movntps|movntpd|movntdq|[a-z]+p[sd]|p[a-z0-9]+|unpck[a-z]+|shufp[sd]|pshuf[a-z]*)$")
STACK = re.compile(r"\((%esp|%ebp)[,)]")
bad_total = 0
for f in files:
    out = subprocess.run([objdump, "-d", "--no-show-raw-insn", f], capture_output=True, text=True).stdout
    func, realigned, hits, results = None, False, [], []
    def flush():
        if func and hits and not realigned:
            results.append((func, hits[:3]))
    for line in out.splitlines():
        m = re.match(r"^[0-9a-f]+ <(.+)>:$", line)
        if m:
            flush(); func, realigned, hits = m.group(1), False, []
            continue
        parts = line.split("\t")
        if len(parts) < 2:
            continue
        ins = parts[-1].strip()
        if not ins:
            continue
        mn = ins.split()[0]
        if re.search(r"and\s+\$0xfffffff0,%esp", ins):
            realigned = True
        if "%xmm" in ins and STACK.search(ins) and mn not in UNALIGNED_OK and SSE_ALIGNED.match(mn) and not mn.startswith("v"):
            hits.append(ins)
    flush()
    if results:
        bad_total += len(results)
        print(f"== {pathlib.Path(f).name}: {len(results)}")
        for fn, h in results[:6]:
            print("   ", fn, "|", " ; ".join(h))
print("total", bad_total, "in", len(files), "files")
