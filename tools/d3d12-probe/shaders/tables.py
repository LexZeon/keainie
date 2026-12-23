#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""写出 others_tables.ll（DXIL 汇编）：局部数组在开头一格一格填、后面按动态下标读，八种填法。

微软的编译器碰到整张都是常数的表会自己挪成常量，不会留成这样；别家（Mesa）就是这么出的。苹果的着色器编译器碰到「先清零、再逐格填常数」
会把后面的格子丢成 0，所以要有题看着。用法：tables.py > others_tables.ll；tables.py flat > others_flat.ll（一条分支也没有的），再 ask.sh ll。
每个线程读四个数 i y z w，写八个数，一张表一个。
"""

import sys

flat = sys.argv[1:] == ["flat"]


def value(table, i):  # 有正有负，三个里大约一个是 0
    n = (i * 7919 + table * 104729 + (i * i) % 13) % 1000003
    return 0 if n % 3 == 0 else n % 19 - 9


code, reads = [], []


def put(array, count, at, what, kind="i32", tag=""):
    name = f"%{array}_{tag}{at}"
    code.append(f"  {name} = getelementptr inbounds [{count} x {kind}], [{count} x {kind}]* %{array}, i32 0, i32 {at}")
    code.append(f"  store {kind} {what}, {kind}* {name}, align 4")


def get(array, count, at, name, kind="i32"):
    return [f"  %{name}_at = getelementptr inbounds [{count} x {kind}], [{count} x {kind}]* %{array}, i32 0, i32 {at}", f"  %{name} = load {kind}, {kind}* %{name}_at, align 4"]


sizes = {"near": 78, "ints": 128, "twice": 128, "mixed": 128, "later": 128, "again": 100, "half": 128}
for i, step in enumerate(s for a in (-1, 0, 1) for b in (-1, 0, 1) for c in (-1, 0, 1) if a or b or c for s in (a, b, c)):
    put("near", 78, i, step)
for i in range(128):
    put("ints", 128, i, value(1, i))
    put("twice", 128, i, value(2, i))
    put("mixed", 128, i, "%y" if i in (40, 41, 100) else value(3, i))
    put("later", 128, i, value(4, i))
    if i < 100:
        put("again", 100, i, value(5, i))
    if i < 64:
        put("half", 128, i, value(6, i))
for i in range(90):
    put("floats", 90, i, f"{value(7, i) * 0.5:.6e}", "float")
for i in range(0, 128, 3):
    put("twice", 128, i, value(8, i), tag="b")
put("mixed", 128, 41, 5, tag="b")
code += ["  %i100 = urem i32 %i, 100"] + get("again", 100, "%i100", "old")
for i in range(0, 100, 2):
    put("again", 100, i, value(9, i), tag="b")
if not flat: # 后面还有一处按动态下标写，在分支里
    code += ["  %odd = and i32 %y, 1", "  %go = icmp ne i32 %odd, 0", "  br i1 %go, label %touch, label %look", "", "touch:", "  %z128 = and i32 %z, 127",
             "  %later_z = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 %z128", "  store i32 77, i32* %later_z, align 4", "  br label %look", "", "look:"]
code += ["  %i78 = urem i32 %i, 78", "  %i90 = urem i32 %i, 90", "  %i64 = and i32 %i, 63", "  %i128 = and i32 %i, 127"]
code += get("near", 78, "%i78", "r0") + get("ints", 128, "%i128", "r1") + get("floats", 90, "%i90", "r2f", "float") + ["  %r2 = bitcast float %r2f to i32"]
code += get("twice", 128, "%i128", "r3") + get("mixed", 128, "%i128", "r4") + get("later", 128, "%i128", "r5") + get("again", 100, "%i100", "new")
code += ["  %new16 = shl i32 %new, 16", "  %old16 = and i32 %old, 65535", "  %r6 = or i32 %new16, %old16"] + get("half", 128, "%i64", "r7")
allocas = [f"  %{n} = alloca [{c} x i32], align 4" for n, c in sizes.items()] + ["  %floats = alloca [90 x float], align 4"]

base = open(__file__.replace("tables.py", "others_bits.ll"), encoding="utf-8").read().split("\n")
start, end = next(i for i, l in enumerate(base) if l.startswith("define void @main")), next(i for i, l in enumerate(base) if l == "}")
print("; SPDX-License-Identifier: MIT\n; tables.py " + "flat " * flat + "写出来的，别手改")
head = [l for l in base[:start] if not l.startswith(";")]
print("\n".join(head) + "\ndefine void @main() {")
print("\n".join(allocas))
call = base[start + 1:start + 12]
print("\n".join(l for l in call if "%r" not in l.split("=")[0]).replace("%6 =", "%i =").replace("%7 =", "%y =").replace("%8 =", "%z =").replace("%9 =", "%w ="))
print("\n".join(code))
print("""  %out = shl i32 %3, 5
  %out2 = or i32 %out, 16
  call void @dx.op.bufferStore.i32(i32 69, %dx.types.Handle %1, i32 %out, i32 undef, i32 %r0, i32 %r1, i32 %r2, i32 %r3, i8 15)
  call void @dx.op.bufferStore.i32(i32 69, %dx.types.Handle %1, i32 %out2, i32 undef, i32 %r4, i32 %r5, i32 %r6, i32 %r7, i8 15)
  ret void""")
tail = base[end:]
print("\n".join(l for l in tail if "@dx.op.tertiary" not in l and "@dx.op.quaternary" not in l and "@dx.op.binaryWith" not in l))
