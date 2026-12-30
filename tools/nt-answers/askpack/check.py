#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""离线核对题包。带第二个参数时另查收卷情况，不据底座输出判对错。"""
import argparse
from pathlib import Path
import re
import struct
import zipfile

import pack

# 据各题循环和输出点，含 END 行。额外诊断、部分失败也保留，列出来交给人看。
LINES = (6, 11, 17, 32, 9, 10, 20, 6, 12, 10, 8, 16, 36, 8, 10, 16, 7, 12,
         12, 10, 6, 58, 12, 1, 14, 8, 6, 28, 18, 7, 22, 25, 80, 9, 4, 26, 10, 1, 8, 9)


def require(ok, what):
    if not ok:
        raise ValueError(what)


def check_table():
    text = (pack.ROOT.parents[1] / "docs/research/questions-for-windows.md").read_text(encoding="utf-8")
    rows = [re.sub(r'<a id="[^"]+"></a>', '', r).strip('| ').split(' | ')
            for r in text.splitlines() if r.startswith('| ') and '×' in r.split(' | ')[1]]
    previous = 26
    require(len(LINES) == len(pack.PAPERS) <= len(rows), "卷数不符")
    for rank, row in enumerate(rows, 1):
        a, b = map(int, row[1].split('×'))
        require(row[0] == f"{rank:02d}" and 1 <= a*b <= previous, row[0])
        previous = a*b
        for path in re.findall(r'\]\(../../tools/nt-answers/([^)]+)\)', ' '.join(row)):
            require((pack.ROOT / path).is_file(), path)
        if rank <= len(LINES):
            name, libs = pack.PAPERS[rank - 1]
            require(5 <= int(row[2]) <= 10 and row[3].startswith(f"[{name}]("), name)
            require(row[5] == (libs or "无"), name)
    print(f"表中 {len(rows)} 组，入包 {len(LINES)} 份")


def check_zip(path):
    check_table()
    runs = {}
    with zipfile.ZipFile(path) as z:
        require(z.testzip() is None, "压缩包校验失败")
        files = set(z.namelist())
        require(len(files) == len(z.namelist()), "包内重名")
        files.remove("README.txt")
        require(z.read("README.txt") == pack.instructions(), "说明不符")
        files.remove("run.cmd")
        files.remove("src/labelgone.rc")
        require(z.read("src/labelgone.rc") == (pack.ROOT / "labelgone.rc").read_bytes(), "清单不符")
        commands = z.read("run.cmd").decode("ascii")
        for i, (name, _) in enumerate(pack.PAPERS, 1):
            stem = Path(name).name
            paper = f"q{i:02d}-{stem}"
            src = f"src/{paper}.c"
            files.remove(src)
            code = z.read(src)
            require(code == pack.source(pack.ROOT / (name + ".c")).encode("utf-8"), src)
            require(b'#include "' not in code and b'_IONBF' in code, src)
            for bits, machine in [(32, 0x14c), (64, 0x8664)]:
                for ver in (["", "-v6"] if stem == "label" else [""]):
                    base = f"{paper}-{bits}{ver}"
                    exe = base + ".exe"
                    files.remove(exe)
                    data = z.read(exe)
                    # 据 PE Format 的 e_lfanew 和 COFF Machine，只看自己刚编的文件头。
                    offset = struct.unpack_from("<I", data, 0x3c)[0]
                    require(data[:2] == b'MZ' and data[offset:offset+4] == b'PE\0\0' and
                            struct.unpack_from("<H", data, offset+4)[0] == machine, exe)
                    require(b"/Users/" not in data and b"\\Users\\" not in data, exe)
                    for arg in pack.ARGS.get(stem, ("",)):
                        tag = base + ("-" + arg if stem in ("label", "unichar") else "")
                        require(tag not in runs and re.fullmatch(r"[A-Za-z0-9 _,.-]*", arg), tag)
                        runs[tag] = LINES[i - 1]
                        cmd = f"..\\..\\{exe} {arg} >..\\..\\answers\\{tag}.txt 2>..\\..\\answers\\{tag}.err\r\n"
                        require(commands.count(cmd) == commands.count(f"echo {tag}\t%rc%\r\n") == 1, tag)
        require(not files and commands.count(".exe ") == len(runs), "包含清单外文件或命令")
    print(f"源码、架构、参数、输出和退出码位置核对完毕，共 {len(runs)} 次启动")
    return runs


def review(folder, runs):
    status = {}
    problems = []
    for line in (folder / "status.tsv").read_bytes().splitlines():
        fields = line.split()
        if len(fields) != 2 or not re.fullmatch(rb'-?[0-9]+', fields[1]):
            problems.append("退出码格式不对")
            continue
        tag = fields[0].decode("ascii", errors="replace")
        if tag not in runs or tag in status:
            problems.append("未知或重复的题号")
            continue
        status[tag] = int(fields[1])
    for tag, count in runs.items():
        if tag not in status:
            problems.append(f"{tag} 缺退出码")
        elif status[tag]:
            problems.append(f"{tag} 退出码 {status[tag]}")
        out, err = folder / (tag + ".txt"), folder / (tag + ".err")
        if not out.is_file() or not err.is_file():
            problems.append(f"{tag} 缺输出文件")
            continue
        data = out.read_bytes()
        n = len(data.splitlines())
        if n != count or not data.endswith(b'\n'):
            problems.append(f"{tag} 收到 {n} 行，通常 {count} 行，检查是否中断")
        if err.stat().st_size or b"incomplete" in data or b"setup" in data:
            problems.append(f"{tag} 有诊断")
    return problems


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("answers", type=Path, nargs="?")
    args = parser.parse_args()
    expected = check_zip(args.archive)
    if args.answers:
        issues = review(args.answers, expected)
        for issue in issues:
            print(issue)
        print(f"收卷待看 {len(issues)} 项")
        raise SystemExit(bool(issues))
