# SPDX-License-Identifier: MIT
"""按 Learn 的 flatteningTolerance 比 d2dgeom 两份输出。差异逐行列出，缺题也算。"""
import argparse
import gzip
import math
from pathlib import Path


def read(path):
    rows = {}
    data = Path(path).read_bytes()
    if data[:2] == b"\x1f\x8b":
        data = gzip.decompress(data)
    lines = data.decode("utf-8-sig").splitlines()
    if not lines or lines.pop() != "END":
        raise ValueError(f"{path} 没跑完")
    for line in lines:
        key, *fields = line.split("\t")
        if key in rows or len(fields) not in (1, 2) or "OVERFLOW" in fields:
            raise ValueError(f"{path} 记录异常 {key}")
        rows[key] = fields
    if not rows:
        raise ValueError(f"{path} 没有题")
    return rows


def near(a, b, eps):
    if a == b:
        return True
    try:
        if math.isnan(float(a)) and math.isnan(float(b)):
            return True
        return math.isclose(float(a), float(b), abs_tol=eps, rel_tol=1.1e-5)
    except ValueError:
        return a == b


def compare(key, ref, got):
    if not ref or not got:
        return "缺题"
    shape, case, method = key.split("/")
    a, b = ref[0].split(), got[0].split()
    if len(a) != len(b) or len(ref) != len(got) or a[0] != b[0]:
        return "返回码或格式"
    if case == "null" or method.startswith(("fill", "stroke", "relation", "style")):
        return "" if a == b else "结果"
    # 只给细分误差留余量。面积用一条沿外框的窄带作初筛，格点仍逐个核对。
    t = [.25, .25, .01, 2, .25, .25][int(case)]
    straight = shape not in {"ellipse", "round", "curve", "arc", "group", "trans"}
    if method.startswith("wide"):
        # 线头、线角和强制圆角也会引入曲线。开口的第 1 种样式以圆头结束。
        style = int(method[5:] if method.startswith("widen") else method[4:])
        straight &= style not in {2, 6} and shape != "flags"
        straight &= not (shape == "open" and style in {1, 5})
    eps = 1e-4 if straight or method == "bounds" else t
    if a[0] != "00000000":
        return ""
    if len(ref) == 1:
        if method.startswith("segment") and a[5:7] != b[5:7]:
            return "段号或图号"
        if method == "area":
            eps *= 100
        if method == "length":
            eps *= 8
        return "" if all(near(x, y, eps) for x, y in zip(a[1:], b[1:])) else "数值"
    if len(a) != 9 or a[1] != b[1] or len(a[8]) != 100 or len(b[8]) != 100:
        return "回读"
    if a[1] != "00000000":
        return "无法回读"
    if a[8] != b[8]:
        return f"格点差 {sum(x != y for x, y in zip(a[8], b[8]))}"
    l, u, r, d = map(float, a[4:8])
    if not near(a[3], b[3], eps * max(1, 2 * (r - l + d - u))):
        return "面积"
    if any(not near(x, y, eps) for x, y in zip(a[4:8], b[4:8])):
        return "边界"
    if straight:
        p, q = ref[1].split(), got[1].split()
        if a[2] != b[2] or len(p) != len(q) or any(not near(x, y, eps) for x, y in zip(p, q)):
            return "段数或逐点"
    return ""


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("windows")
    parser.add_argument("local")
    args = parser.parse_args()
    ref, got = read(args.windows), read(args.local)
    keys = sorted(ref.keys() | got.keys())
    errors = 0
    for key in keys:
        why = compare(key, ref.get(key), got.get(key))
        if why:
            errors += 1
            print(key, why, ref.get(key, ["-"])[0], got.get(key, ["-"])[0], sep="\t")
    print(f"共 {len(keys)} 题，差异 {errors}")
    raise SystemExit(bool(errors))
