# SPDX-License-Identifier: MIT
"""把 layouts.c 和底座同题的差异按键展开，也能对仓库旧的 w_keyboard.h 答案。"""
import gzip
import re
import sys
from collections import Counter


def rows(path):
    result = {}
    reader = gzip.open if path.endswith(".gz") else open
    with reader(path, "rt", encoding="utf-8-sig") as answers:
        for line in answers:
            name, sep, value = line.rstrip("\r\n").partition("\t")
            if sep and not name.startswith("Window/") and "/" in name:
                if name in result:
                    raise ValueError(f"题名重复 {name}")
                result[name] = value
    return result


def old_us(path, mac):
    checked = 0
    with open(path, encoding="utf-8-sig") as answers:
        for line in answers:
            found = re.fullmatch(r"Window/kb_map([0-4])_(E0)?([0-9A-F]{2})\t(.*)", line.rstrip("\r\n"))
            if not found:
                continue
            kind, extended, block, values = found.groups()
            field = {1: 6, 3: 7}[int(kind)] if extended else int(kind)
            want = dict(pair.split("=") for pair in values.split(",") if pair)
            for key in range(int(block, 16), int(block, 16) + 64):
                actual = mac[f"00000409/key/{key:02x}"].split(",")[field]
                expected = want.get(f"{key:02X}", "0").lower()
                checked += 1
                if actual != expected:
                    yield f"map{kind}/{extended or ''}{key:02x}", expected, actual
    if checked != 1536:
        raise ValueError(f"旧的美式答案只读到 {checked} 格")
    print(f"美式 MapVirtualKeyEx 共 {checked} 格", file=sys.stderr)


def differences(win, mac):
    fields = [*map(str, range(6)), "E0.1", "E0.3", "E1.1", "E1.3"]
    fields += [f"name.{n}" for n in range(4)] + [f"type.{n:x}" for n in range(16)]
    for name in sorted(win.keys() | mac.keys()):
        a, b = win.get(name), mac.get(name)
        if a == b:
            continue
        if a is None or b is None:
            yield name, "有" if a is not None else "无", "有" if b is not None else "无"
        elif "/scan/" in name:
            if len(a) != 1024 or len(b) != 1024:
                raise ValueError(name)
            for i in range(0, 1024, 4):
                if a[i:i+4] != b[i:i+4]:
                    yield f"{name}{i//4:02x}", a[i:i+4], b[i:i+4]
        elif "/key/" in name or "/dead/" in name:
            labels = fields if "/key/" in name else [f"{n:x}" for n in range(16)]
            left, right = (s.rstrip(",").split(",") for s in (a, b))
            if len(left) != len(labels) or len(right) != len(labels):
                raise ValueError(name)
            for label, x, y in zip(labels, left, right):
                if x != y:
                    yield f"{name}/{label}", x, y
        else:
            yield name, a, b


def summary(win, mac):
    # 一道题只有一行。缺整行和同一行里有几格不同分开数，Mac 多出的题另列。
    total = 0
    counts = Counter()
    for layout in dict.fromkeys(k.split("/")[0] for k in win):
        local = Counter()
        for key, value in win.items():
            if not key.startswith(layout + "/") or value == mac.get(key):
                continue
            kind = key.split("/")[1]
            local[kind + ("缺" if key not in mac else "")] += 1
        n = sum(k.startswith(layout + "/") for k in win)
        same = n - sum(local.values())
        total += same
        counts.update(local)
        print(f"{layout} {same}/{n}", dict(local))
    print(f"合计 {total}/{len(win)}，差 {sum(counts.values())} 行，额外 {len(mac.keys() - win.keys())} 行", dict(counts))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--summary"]:
        summary(rows(sys.argv[2]), rows(sys.argv[3]))
        sys.exit(0)
    old = sys.argv[1:2] == ["--old-us"]
    windows, host = sys.argv[2:] if old else sys.argv[1:]
    mac = rows(host)
    if not mac:
        raise ValueError("没有读到 Mac 答案")
    pairs = old_us(windows, mac) if old else differences(rows(windows), mac)
    counts = Counter()
    for key, win, local in pairs:
        print(key, win, local, sep="\t")
        counts[key.partition("/")[0]] += 1
    print(f"差异 {sum(counts.values())} 处", dict(counts), file=sys.stderr)
