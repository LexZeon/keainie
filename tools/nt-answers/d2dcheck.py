# SPDX-License-Identifier: MIT
"""B151 三份题逐键对照。标准答案没有 END，程序自己的输出必须有。"""

import math
from pathlib import Path
import struct
import sys


def rows(path, require_end):
    lines = path.read_text(encoding="utf-8-sig").splitlines()
    if lines and lines[-1] == "END":
        lines.pop()
    elif require_end:
        raise ValueError(f"{path} 缺 END")
    result = {}
    for line in lines:
        key, value = line.split("\t", 1)
        if key in result:
            raise ValueError(f"{path} 重复题名 {key}")
        result[key] = value
    return result


def samples(value, half):
    words = value.split()
    if len(words) != 64 or any(len(w) != (16 if half else 8) for w in words):
        raise ValueError("样点数或像素宽度不对")
    raw = bytes.fromhex("".join(words))
    return struct.unpack(">256e", raw) if half else raw


def pixel_diff(key, expected, observed):
    # d2dpixels.h 逐通道印十六进制；半精度印的是位模式。
    half = key.startswith("rgba16f/")
    ref, got = samples(expected, half), samples(observed, half)
    errors = []
    for i, (a, b) in enumerate(zip(ref, got)):
        if a == b or (math.isnan(a) and math.isnan(b)):
            continue
        delta = abs(a - b)
        if not math.isfinite(delta) or delta > (0.01 if half else 2):
            errors.append((i, a, b))
    if not errors:
        return ""
    i, a, b = errors[0]
    x, y = 4 + i // 4 % 8 * 8, 4 + i // 32 * 8
    channel = ("RGBA" if half else "BGRA")[i % 4]
    return f"{len(errors)} 个分量超差，首个 ({x},{y}) {channel} 真机 {a} 本机 {b}"


def compare(directory, name):
    ref = rows(Path(__file__).parent / name / "windows-2025.tsv", False)
    got = rows(directory / (name + ".out"), True)
    same = missing = within = total = 0
    for key, answer in ref.items():
        value = got.get(key)
        if value == answer:
            same += 1
        if key.endswith("/pixels"):
            total += 1
            if value is not None:
                detail = pixel_diff(key, answer, value)
                if not detail:
                    within += 1
                else:
                    print(f"{key}\t{detail}")
        elif value is not None and value != answer and not key.endswith("/fnv"):
            print(f"{key}\t真机 {answer}\t本机 {value}")
        if value is None:
            missing += 1
            print(f"{key}\t缺行")
    print(f"{name} 完全相同 {same}/{len(ref)}，缺 {missing}，新增 {len(got.keys() - ref.keys())}")
    if total:
        print(f"{name} 容差内的整组样点 {within}/{total}，校验和只计入完全相同")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("用法 python3 d2dcheck.py 存放三份 .out 的文件夹")
    for probe in ("d2dprops", "d2ddraw", "d2dcustom"):
        compare(Path(sys.argv[1]), probe)
