# SPDX-License-Identifier: MIT
"""安装包里装的东西，每次做出来都一样：payload.py <放哪> [大文件几块，平常 1536]（python3 -I 跑）。

几十个小文件（0 字节、1 字节、刚好卡在 512、4096 两边的），中文名、带空格的名、表情的名，深的文件夹，空文件夹，
一个 24 MB 的大文件（16 KB 一块、每块开头写着第几块，压得很小）。时间都是 2026-01-02 03:04:06 UTC。
"""
import os
import sys

WHEN = 1767323046
root = sys.argv[1]
blocks = int(sys.argv[2]) if len(sys.argv) > 2 else 1536
state = 12345


def noise(count):
    """自己带一个线性同余的随机数：不跟着 Python 的版本变"""
    global state
    out = bytearray()
    while len(out) < count:
        state = (state * 1103515245 + 12345) & 0x7FFFFFFF
        out += (state >> 8).to_bytes(3, "little")[:2]
    return bytes(out[:count])


def put(name, content):
    path = os.path.join(root, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as file:
        file.write(content)


put("说明.txt", "\ufeff捏捏演示：验收安装包用的，没有别的用处。\r\n第二行\r\n".encode())
put("例子.nienie", "一份例子文件\r\n".encode())
for number, size in enumerate([0, 1, 2, 511, 512, 513, 4095, 4096, 4097, 9000] * 4):
    put(f"资料/小文件 {number:02}.dat", noise(size))
put("资料/é ß Ω 😀.txt", "表情".encode())
put("资料/一层/两层/三层/最里面的文件.txt", b"deep\r\n")
put("lib/readme.txt", b"library\r\n")
block = noise(16384)
put("大文件.bin", b"".join(b"%08d" % number + block[8:] for number in range(blocks)))
os.makedirs(os.path.join(root, "空文件夹"), exist_ok=True)
for folder, _, names in os.walk(root, topdown=False):
    for name in names:
        os.utime(os.path.join(folder, name), (WHEN, WHEN))
    os.utime(folder, (WHEN, WHEN))
