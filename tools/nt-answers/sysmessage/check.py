# SPDX-License-Identifier: MIT
"""按微软 RESOURCEHEADER、MESSAGE_RESOURCE_{DATA,BLOCK,ENTRY} 查 Wine wmc 的 winerror.res。
用编好的 32 位消息号，免得把低 16 位一样、设施号不同的 HRESULT 当成重号。
可再给几份 sysmessage.c 的原始输出，逐号对照。用法见 docs/research/sysmsg.md。
"""

from pathlib import Path
from struct import unpack_from
import sys


def present(path):
    bits = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line == "END":
            break
        key, runs = line.split("\t")
        if key != f"系统消息/{len(bits)}":
            sys.exit(f"{path} 在 {key} 处不连续")
        for run in runs.split():
            value, _, length = run.partition("*")
            if value not in ("0", "1"):
                sys.exit(f"{path} 有不认识的值 {value}")
            bits.extend([value] * int(length or "1"))
    if len(bits) != 20001:
        sys.exit(f"{path} 只解出 {len(bits)} 个号")
    return {i for i, value in enumerate(bits) if value == "1"}


def read_table(data, lang):
    messages = {}
    count, = unpack_from("<I", data)
    for block in range(count):
        first, last, pos = unpack_from("<III", data, 4 + block * 12)
        for number in range(first, last + 1):
            size, flags = unpack_from("<HH", data, pos)
            if not flags & 1 or size < 6 or pos + size > len(data):
                sys.exit(f"{lang:04x} 消息项格式不对 {number:#x}")
            raw = data[pos + 4:pos + size].decode("utf-16-le")
            message = raw.partition("\0")[0].strip()
            if not message:
                sys.exit(f"{lang:04x} 空串 {number:#x}")
            if number in messages:
                sys.exit(f"{lang:04x} 重号 {number:#x}")
            messages[number] = message
            pos += size
    return messages


def tables(path):
    data = path.read_bytes()
    pos = 0
    while pos < len(data):
        # wmc 的类型、名字都用数字，首项是空头。英文可能另有高优先级的译表。
        size, header, kind, lang = unpack_from("<II2xH10xH", data, pos)
        if header != 32 or pos + header + size > len(data):
            sys.exit(f"{path} 在 {pos} 处不是预期的资源头")
        pos += header
        if kind == 11:  # RT_MESSAGETABLE
            yield lang, read_table(data[pos:pos + size], lang)
        pos += (size + 3) & ~3


def main(resource, results):
    windows = present(Path(__file__).with_name("windows-2025.tsv"))
    languages = set()
    ids = None
    for lang, messages in tables(resource):
        languages.add(lang)
        if ids is None:
            ids = set(messages)
        elif messages.keys() != ids:
            sys.exit(f"{lang:04x} 与首表不同的号 {sorted(messages.keys() ^ ids)}")
        if lang == 0x804:
            for number, message in messages.items():
                if not any("\u4e00" <= c <= "\u9fff" for c in message):
                    sys.exit(f"简体中文缺译 {number:#x}")
    if not ids or not {0x409, 0x804} <= languages:
        sys.exit("缺少英文或简体中文消息表")
    low = {n for n in ids if n <= 20000}
    if low - windows:
        sys.exit(f"真机没有字的号 {sorted(low - windows)}")
    print(f"语言 {len(languages)} 每表 {len(ids)} 重号 0 空串 0 简中缺译 0")
    print(f"普通号 {len(low)}/{len(windows)} 还差 {len(windows - low)} 高号 {len(ids - low)}")
    for result in results:
        diff = present(result) ^ low
        if diff:
            sys.exit(f"{result} 与编译结果不同的号 {sorted(diff)}")
        print(f"{result.name} 逐号相符")


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit("用法：python3 check.py winerror.res [sysmessage 的输出文件 …]")
    main(Path(sys.argv[1]), map(Path, sys.argv[2:]))
