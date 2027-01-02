#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""System.Drawing 要编哪些文件：base/mono/drawing-files.py <mono 源码树>，一行一个，从树根算起。

照 mono 自己给 Windows 的那两张单子（win32_net_4_x_System.Drawing.dll{,.exclude}.sources）：#include 的并进来，不要的去掉。
用总的那张也编得过，但双缓冲和打印是给 Linux 的那一套，和官方附件里的不是一回事。
"""
import os
import sys

root, folder = sys.argv[1], "mcs/class/System.Drawing"


def read(name):
    with open(os.path.join(root, folder, name), encoding="utf-8-sig") as lines:
        for line in map(str.strip, lines):
            if line.startswith("#include "):
                yield from read(line.split(None, 1)[1])
            elif line and not line.startswith("#"):
                yield os.path.normpath(os.path.join(folder, line))


out = set(read("win32_net_4_x_System.Drawing.dll.exclude.sources"))
print("\n".join(name for name in dict.fromkeys(read("win32_net_4_x_System.Drawing.dll.sources")) if name not in out))
