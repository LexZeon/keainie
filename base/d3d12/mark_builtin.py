#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 给 dll 写上「内置」记号：mark_builtin.py <dll>。为什么要，见 build.sh
import struct, sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
pe = struct.unpack_from("<I", data, 0x3C)[0]
mark = b"Wine builtin DLL\0"
assert data[:2] == b"MZ" and pe >= 0x40 + len(mark), "DOS 头后面放不下记号"
data[0x40:pe] = mark + bytes(pe - 0x40 - len(mark))
open(path, "wb").write(data)
