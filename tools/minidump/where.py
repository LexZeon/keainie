#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 读 Windows 程序崩溃时留下的小转储（.dmp），说出崩在哪个 dll 的哪个偏移、栈上能认出来的返回地址。
# 格式照公开文档（MINIDUMP_HEADER、MINIDUMP_DIRECTORY、MINIDUMP_EXCEPTION_STREAM、MINIDUMP_MODULE_LIST、
# MINIDUMP_MEMORY_LIST、MINIDUMP_MEMORY64_LIST、x64 的 CONTEXT）。只认 x64。
# 用法：python3 -I tools/minidump/where.py <文件.dmp> [栈上最多列几个，默认 40]
# 栈上的地址是挨个扫出来的，里面有旧值（以前调用留下的），只当线索；拿到偏移后对照自己 dll 的符号（x86_64-w64-mingw32-nm）。
import struct
import sys

data = open(sys.argv[1], 'rb').read()
most = int(sys.argv[2]) if len(sys.argv) > 2 else 40
signature, version, count, directory = struct.unpack_from('<IIII', data, 0)
if signature != 0x504D444D:  # 'MDMP'
    sys.exit('不是小转储')
streams = {}
for i in range(count):
    kind, size, where = struct.unpack_from('<III', data, directory + 12 * i)
    streams.setdefault(kind, []).append((size, where))


def text(where):
    length = struct.unpack_from('<I', data, where)[0]
    return data[where + 4:where + 4 + length].decode('utf-16le', 'replace')


modules = []  # 流 4：模块表，每项 108 字节
for _, where in streams.get(4, []):
    for i in range(struct.unpack_from('<I', data, where)[0]):
        item = where + 4 + 108 * i
        base, size = struct.unpack_from('<QI', data, item)
        modules.append((base, size, text(struct.unpack_from('<I', data, item + 20)[0]).split('\\')[-1]))


def name(address):
    for base, size, module in modules:
        if base <= address < base + size:
            return '%s+%x' % (module, address - base)
    return None


memory = []
for _, where in streams.get(9, []):  # 流 9：Memory64List，内容接在一起放
    ranges, offset = struct.unpack_from('<QQ', data, where)
    for i in range(ranges):
        start, size = struct.unpack_from('<QQ', data, where + 16 + 16 * i)
        memory.append((start, size, offset))
        offset += size
for _, where in streams.get(5, []):  # 流 5：MemoryList
    for i in range(struct.unpack_from('<I', data, where)[0]):
        start, size, at = struct.unpack_from('<QII', data, where + 4 + 16 * i)
        memory.append((start, size, at))


def read(address, size):
    for start, length, at in memory:
        if start <= address and address + size <= start + length:
            return data[at + address - start:at + address - start + size]
    return b''


for _, where in streams.get(6, []):  # 流 6：异常
    thread = struct.unpack_from('<I', data, where)[0]
    code, _, _, address = struct.unpack_from('<IIQQ', data, where + 8)
    params = struct.unpack_from('<I', data, where + 8 + 24)[0]
    info = struct.unpack_from('<%dQ' % min(params, 15), data, where + 8 + 32)
    print('异常：线程 %x 代码 %08x 地址 %x %s 参数 %s' % (thread, code, address, name(address) or '', ' '.join(hex(x) for x in info)))
    if code == 0xC0000005 and len(info) >= 2:
        print('      访问违例：%s 地址 %x' % ({0: '读', 1: '写', 8: '执行'}.get(info[0], '?'), info[1]))
    size, at = struct.unpack_from('<II', data, where + 8 + 152)
    context = data[at:at + size]
    rip, rsp = struct.unpack_from('<Q', context, 0xF8)[0], struct.unpack_from('<Q', context, 0x98)[0]
    registers = ['rax', 'rcx', 'rdx', 'rbx', 'rsp', 'rbp', 'rsi', 'rdi']
    print('rip %x %s' % (rip, name(rip) or ''))
    print(' '.join('%s=%x' % (registers[i], struct.unpack_from('<Q', context, 0x78 + 8 * i)[0]) for i in range(8)))
    stack = read(rsp, 0x2000) or read(rsp, 0x800)
    shown = 0
    for i in range(0, len(stack) - 8, 8):
        value = struct.unpack_from('<Q', stack, i)[0]
        if name(value) and shown < most:
            print('  栈+%x %x %s' % (i, value, name(value)))
            shown += 1
print('模块 %d 个' % len(modules))
