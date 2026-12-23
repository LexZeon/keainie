#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""把真 Windows 上 dxc 编出来的 DXIL 写成字节数组头文件：dxil_header.py <hlsl 文件名> <命令行，用 | 隔开> <dxil 文件>… > x_dxil.h

dxil 文件来自探路分支上的 answers 工作流（Windows SDK 自带的 dxc，见 triangle_dxil.h 的说明），数组名就是文件名（点换成下划线）。
"""
import hashlib
import os
import sys

# Windows 上标准输出默认按系统代码页编，写不了中文：固定成 UTF-8、换行用 \n
sys.stdout.reconfigure(encoding="utf-8", newline="\n")

hlsl, commands, files = os.path.basename(sys.argv[1]), sys.argv[2].split("|"), sys.argv[3:]
print("// SPDX-License-Identifier: MIT")
if files[0].endswith(".dxbc"): # 老字节码：着色器模型 5.x，老编译器 fxc 编的
    print(f"// {hlsl} 编出来的老字节码（着色器模型 5.x），给 D3D12 探针用。不是手写的：")
    print("// 在 GitHub 的 Windows Server 2025 运行器上用 Windows SDK 10.0.26100.0 自带的 fxc（10.1）编的（ask.sh fxc），")
else:
    print(f"// {hlsl} 编出来的 DXIL（带签名），给 D3D12 探针用。不是手写的：")
    print("// 在 GitHub 的 Windows Server 2025 运行器上用 Windows SDK 10.0.26100.0 自带的 dxc（dxcompiler 1.9.2602.17）编的，")
for command in commands:
    print(f"//   {command.strip()}")
print("// 要重编：改 hlsl，在探路分支上跑一遍同样的命令，用 dxil_header.py 换进来。")
for path in files:
    data = open(path, "rb").read()
    name = os.path.basename(path).replace(".", "_")
    print(f"// {os.path.basename(path)}：{len(data)} 字节，sha256 {hashlib.sha256(data).hexdigest()}")
    print(f"static const unsigned char {name}[{len(data)}] = {{")
    for at in range(0, len(data), 20):
        print("    " + " ".join(f"0x{b:02x}," for b in data[at:at + 20]))
    print("};")
