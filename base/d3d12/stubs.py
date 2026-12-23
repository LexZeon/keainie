#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""给 COM 接口生成「还没做」的桩：stubs.py <预处理过的头文件> <接口名>… > stubs.h

D3D12、DXGI 的接口一个有几十个方法，我们一关一关地做。没做到的方法不能让程序崩，也不能悄悄装作成功：
桩答 E_NOTIMPL（没有返回值的什么都不做），头一次被调到时往标准错误打一行「没做 接口::方法」，好知道软件撞上了哪些。
方法的写法从 mingw-w64 的公开头文件（d3d12.h、dxgi*.h）预处理以后读出来，原样照抄参数，所以和编译器看到的一字不差。
每个接口出一个 `Stub_<接口>`：它自己和它所有上级接口的方法都有桩，IUnknown 的三个不出（Com<> 模板做）。
"""
import re
import sys

text = open(sys.argv[1], encoding="utf-8", errors="replace").read()
blocks = {}
for found in re.finditer(r"^(\w+) : public (\w+)\s*\{(.*?)^\};", text, re.M | re.S):
    blocks[found.group(1)] = (found.group(2), found.group(3))
method = re.compile(r"virtual\s+([^;{}()]+?)\s*__attribute__\(\(__stdcall__\)\)\s+(\w+)\s*\(([^;{}]*?)\)\s*=\s*0\s*;", re.S)

print("// 由 stubs.py 生成，别改。")
for name in sys.argv[2:]:
    chain = []
    at = name
    while at != "IUnknown":
        if at not in blocks:
            sys.exit(f"头文件里没找到接口 {at}")
        chain.append(at)
        at = blocks[at][0]
    print(f"struct Stub_{name} : {name} {{")
    seen = set()
    for interface in chain:
        for returns, called, arguments in method.findall(blocks[interface][1]):
            arguments = " ".join(arguments.split())
            key = (called, arguments)
            if key in seen:
                continue
            seen.add(key)
            returns = " ".join(returns.split())
            if returns == "void":
                body = ""
            elif returns == "HRESULT":
                body = " return E_NOTIMPL;"
            elif returns.endswith("*") and "*__ret" in arguments:
                body = " *__ret = {}; return __ret;"
            else:
                body = " return {};"
            print(f'    {returns} KGPU_HOOKED {called}({arguments}) override {{ static bool said; kgpu_not_done(said, "{interface}::{called}");{body} }}')
    print("};")
