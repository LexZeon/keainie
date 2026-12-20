# SPDX-License-Identifier: MIT
"""照微软公开的快捷方式格式（[MS-SHLLINK] Open Specifications）写一个 .lnk，给外壳的开始菜单用（里程碑 M7，ADR 0313）。

用法（python3 -I 跑）：lnk.py <写到哪> <目标的 Windows 路径> [工作目录] [参数]

只写外壳和 Windows 认的最少几块：文件头、LinkInfo（本地路径，ANSI 和 UTF-16 两份）、工作目录、参数。
没有 LinkTargetIDList：Windows 照 LinkInfo 里的本地路径找目标。
"""
import struct
import sys


def utf16(text):
    return text.encode("utf-16-le") + b"\0\0"


def counted(text):
    return struct.pack("<H", len(text)) + text.encode("utf-16-le")


def link(target, directory="", arguments=""):
    flags = 0x2 | 0x80  # HasLinkInfo、IsUnicode
    if directory:
        flags |= 0x10
    if arguments:
        flags |= 0x20
    clsid = bytes.fromhex("0114020000000000c000000000000046")
    header = struct.pack("<I16sII", 0x4C, clsid, flags, 0x20) + bytes(24) + struct.pack("<IIIH", 0, 0, 1, 0) + bytes(10)
    assert len(header) == 0x4C

    volume = struct.pack("<IIII", 0x11, 3, 0, 0x10) + b"\0"  # 固定盘、没有卷标
    ansi = target.encode("mbcs" if sys.platform == "win32" else "ascii", "replace") + b"\0"
    head_size = 0x24
    volume_at = head_size
    base_at = volume_at + len(volume)
    suffix_at = base_at + len(ansi)
    base_w_at = suffix_at + 1
    suffix_w_at = base_w_at + len(utf16(target))
    size = suffix_w_at + 2
    info = struct.pack("<IIIIIIIII", size, head_size, 1, volume_at, base_at, 0, suffix_at, base_w_at, suffix_w_at)
    info += volume + ansi + b"\0" + utf16(target) + b"\0\0"
    assert len(info) == size

    strings = b""
    if directory:
        strings += counted(directory)
    if arguments:
        strings += counted(arguments)
    return header + info + strings + struct.pack("<I", 0)


if __name__ == "__main__":
    out, target = sys.argv[1], sys.argv[2]
    directory = sys.argv[3] if len(sys.argv) > 3 else ""
    arguments = sys.argv[4] if len(sys.argv) > 4 else ""
    with open(out, "wb") as f:
        f.write(link(target, directory, arguments))
