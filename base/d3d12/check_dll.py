# SPDX-License-Identifier: MIT
"""编好的 dll 里，虚表这些指针表指得对不对：只读数据里每个指向代码的 8 字节，都要正好是某个函数的开头。

函数的开头从展开表（.pdata，公开的 PE 格式）里拿，GCC 给每个函数都写一条。凭什么要查：v5-74 给函数开头加一条空指令
（ms_hook_prologue，给覆盖层挂钩子用），类里面写的方法各占一个可合并的节，汇编器把标号前的 32 字节填充算了两遍，
虚表里的地址全偏了 0x20，编得过、一调就崩。CI 只编不跑，光编过看不出来。
    python3 -I check_dll.py <dll>…
"""
import struct
import sys


def check(path):
    data = open(path, "rb").read()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    count, optional = struct.unpack_from("<H", data, pe + 6)[0], struct.unpack_from("<H", data, pe + 20)[0]
    base = struct.unpack_from("<Q", data, pe + 24 + 24)[0]
    unwind_at, unwind_bytes = struct.unpack_from("<II", data, pe + 24 + 112 + 3 * 8)
    sections = []
    for i in range(count):
        name, size, at, raw_size, raw = struct.unpack_from("<8sIIII", data, pe + 24 + optional + 40 * i)
        sections.append((name.rstrip(b"\0").decode(), at, min(size, raw_size), raw))

    def body(at, size):
        for _, start, length, raw in sections:
            if start <= at < start + length:
                return data[raw + at - start : raw + at - start + size]
        return b""

    starts = {begin for begin, _, _ in struct.iter_unpack("<III", body(unwind_at, unwind_bytes)) if begin}
    text = next(s for s in sections if s[0] == ".text")
    good, bad = 0, []
    for name, at, size, raw in sections:
        if name not in (".rdata", ".data"):
            continue
        for offset in range(0, size - 7, 8):
            to = struct.unpack_from("<Q", data, raw + offset)[0] - base
            if not text[1] <= to < text[1] + text[2]:
                continue
            if to in starts:
                good += 1
            else:
                bad.append((name, at + offset, to))
    for name, at, to in bad[:8]:
        near = max((s for s in starts if s <= to), default=0)
        print(f"{path}：{name} 里 {at:#x} 那一格指着 {to:#x}，不是函数开头（最近的开头是 {near:#x}，差 {to - near:#x}）", file=sys.stderr)
    if bad or not good:
        print(f"{path}：指对的 {good} 个，指错的 {len(bad)} 个", file=sys.stderr)
        return False
    return True


if __name__ == "__main__":
    sys.exit(0 if all([check(path) for path in sys.argv[1:]]) else 1)
