# SPDX-License-Identifier: MIT
"""照 PNG 规范造隔行和顺序图，不走被测的 WIC 编码器。输出给 windres。"""
import struct
import sys
import zlib
from pathlib import Path


def chunk(name, data):
    return (struct.pack(">I", len(data)) + name + data
            + struct.pack(">I", zlib.crc32(name + data)))


def packed_period(x0, dx, y, bits, indices):
    # PNG 规范的扫描线从高位起排。每遍独立打包，整图每 64 列重复。
    values = [((x * 5 ^ (x >> 1) ^ (x >> 4) ^ y * 11 ^ (y >> 8)) & ((1 << bits) - 1))
              for x in range(x0, 64, dx)]
    data = 0
    for value in values:
        if indices:
            value = indices[value]
        data = (data << bits) | value
    return data.to_bytes(len(values) * bits // 8, "big")


def image(width, height, bits, color, interlace=True, palette=None, alpha=None):
    header = struct.pack(">IIBBBBB", width, height, bits, color, 0, 0, interlace)
    result = bytearray(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header))
    result += chunk(b"tEXt", b"Title\0Adam7")
    indices = None
    if color == 3:
        order = palette or range(1 << bits)
        # 颜色表反排时索引也反排。短表只用前三色，第四色的位置改用首色。
        if palette:
            indices = [order.index(i % len(order)) for i in range(1 << bits)]
        result += chunk(b"PLTE", bytes(c for i in order for c in (i, 255 - i, i * 13)))
        if alpha is not None:
            result += chunk(b"tRNS", bytes([alpha]))
    compressor = zlib.compressobj(2)
    # RGB 和 RGBA 以 32 列为周期。16 位按网络字节序，两个字节分别验。
    adam7 = ((0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8),
             (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2))
    for x0, y0, dx, dy in (adam7 if interlace else [(0, 0, 1, 1)]):
        count = len(range(x0, width, dx))
        channels = {0: 1, 2: 3, 3: 1, 6: 4}[color]
        row_bits = count * bits * channels
        size = (row_bits + 7) // 8
        previous = None
        for y in range(y0, height, dy):
            if bits < 8:
                period = packed_period(x0, dx, y, bits, indices)
            else:
                period = bytes((x * 5 + y * 11 + y // 256 + c * 29) & 255
                               for x in range(x0, 32, dx) for c in range(channels * bits // 8))
            # PNG Up 滤波逐字节减上一行，强制跳行和回读也要解对前面的行。
            # 先对一个周期做差。末字节补位前须分别清掉两行的空位。
            mask = 0xff << (-row_bits % 8)
            last = (size - 1) % len(period)
            tail = period[last] & mask
            filtered = period
            if previous:
                tail = (tail - (previous[last] & mask)) & 255
                filtered = bytes((a - b) & 255 for a, b in zip(period, previous))
            line = (filtered * (size // len(filtered) + 1))[:size - 1] + bytes([tail])
            packet = compressor.compress((b"\2" if previous else b"\0") + line)
            if not interlace:
                previous = period
            if packet:
                result += chunk(b"IDAT", packet)
    return result + chunk(b"IDAT", compressor.flush()) + chunk(b"IEND", b"")


def main(directory):
    with (directory / "wicadam.rc").open("w", encoding="ascii") as resources:
        # 第 7～9 张每行恰多一个像素，若忘了向上取整就只有 128 MiB。
        # 第 10 张比第 7 张宽一个像素，行距相同，供回读时换流。
        cases = [(37, 23, 8, 2), (8193, 5505, 8, 2), (4097, 4097, 16, 6),
                 (37, 23, 1, 3), (37, 23, 2, 0), (37, 23, 4, 3),
                 (65537, 16384, 1, 0), (32769, 16384, 2, 3), (16385, 16384, 4, 0),
                 (65538, 16384, 1, 0),
                 # 同 7～9，改成顺序图。另加一张恰好 128 MiB、每行无补位的对照。
                 (65537, 16384, 1, 0, False), (32769, 16384, 2, 3, False),
                 (16385, 16384, 4, 0, False), (32768, 16384, 2, 0, False),
                 # 15、16 与 8、12 同色异序。17、18 只给 12 的首色写透明度。
                 (32769, 16384, 2, 3, True, (3, 2, 1, 0)), (32769, 16384, 2, 3, False, (3, 2, 1, 0)),
                 (32769, 16384, 2, 3, False, None, 0), (32769, 16384, 2, 3, False, None, 255),
                 (32769, 16384, 2, 3, False, (0, 1, 2))]
        for index, args in enumerate(cases, 1):
            name = f"adam{index}.png"
            (directory / name).write_bytes(image(*args))
            print(f'{index} RCDATA "{name}"', file=resources)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
