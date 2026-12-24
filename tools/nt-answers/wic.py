#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""从真 Windows 对 wic.c 的回答做出 base/crates/nt/src/wic.tsv：图像组件（WIC）的解码器、编码器、转换器、元数据读写器、像素格式各怎么登记。

  python3 wic.py <wincodec.h> [底座上跑 wic.exe info 的输出] > ../../base/crates/nt/src/wic.tsv

像素格式的 GUID 从公开头文件 wincodec.h 查；给了第二个参数，就只留在底座上建得出来的（class=0），借来的 windowscodecs.dll 没有的不登记。"""
import os
import re
import sys

here = os.path.dirname(os.path.abspath(__file__))
rows = [line.rstrip("\n").split("\t", 1) for line in open(os.path.join(here, "wic/windows-2025.tsv"))]
header = open(sys.argv[1]).read()
have = None
if len(sys.argv) > 2:
    have = {m.group(1) for m in re.finditer(r"^Wic/(?:decoder|encoder|converter|reader|writer)_(\{[^}]*\})\tclass=0 ", open(sys.argv[2]).read(), re.M)}

guid_of = {}
for name, args in re.findall(r"DEFINE_GUID\(GUID_WICPixelFormat(\w+), *([^)]*)\)", header):
    n = [int(x, 16) for x in args.split(",")]
    guid_of[name] = "{%08x-%04x-%04x-%02x%02x-%s}" % (n[0], n[1], n[2], n[3], n[4], "".join("%02x" % x for x in n[5:]))

print("# 从真 Windows Server 2025 的回答（tools/nt-answers/wic/windows-2025.tsv）用 tools/nt-answers/wic.py 做的，不手改")
known = set()
for key, answer in rows:
    m = re.match(r"Wic/format_(\w+)$", key)
    if not m or not answer.startswith("0 type=20"):
        continue
    name = m.group(1)
    f = re.match(r"0 type=20 bits=(\d+) channels=(\d+) numeric=(\d+) clear=(\d) name=(.*) masks=(.*)$", answer)
    known.add(name)
    print("\t".join(["pixel", guid_of[name], name, f[5], f[1], f[2], f[3], f[4], "" if "[" in f[6] else f[6]]))

FIELDS = ["name", "container", "ext", "mime", "does", "formats", "patterns", "metadata", "containers"]
for key, answer in rows:
    m = re.match(r"Wic/(decoder|encoder|converter|reader|writer)_(\{[^}]*\})$", key)
    if not m or (have is not None and m[2] not in have):
        continue
    kind, clsid = m.groups()
    got = {}
    for name in FIELDS:
        f = re.search(r" %s=(.*?)(?= (?:vendor|name|author|version|spec|container|ext|mime|color|maker|models|does|formats|patterns|metadata|containers|in\d+|out\d+)=|$)" % name, answer)
        got[name] = f[1] if f else ""
    formats = ",".join(n for n in got["formats"].split(",") if n in known)
    if kind in ("decoder", "encoder"):
        print("\t".join([kind, clsid, got["name"], got["container"], got["ext"], got["mime"], formats, got["patterns"]]))
    elif kind == "converter":
        print("\t".join([kind, clsid, got["name"], formats]))
    else:
        boxes = got["containers"].split(",") if got["containers"] else []
        inside = {i: [] for i in range(len(boxes))}
        for i, pattern in re.findall(r" in(\d+)=(\S+)", answer):
            inside[int(i)].append(pattern)
        print("\t".join([kind, clsid, got["name"], got["metadata"], got["does"], " ".join(b + "=" + ",".join(inside[i]) for i, b in enumerate(boxes))]))
