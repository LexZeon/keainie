#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""ADR 0322。按清单验包，按解开后的字节逐项比较。不给运行时装任何东西。"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import sys
import tarfile

DOC = "share/doc/keainie-base"
SEED = "share/keainie/firstopen.bin"
BINS = ("x86_64-windows", "i386-windows")


def inventory(mesa=False):
    files = {}
    for line in Path(__file__).with_name("package-files.txt").read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        if line.startswith("["):
            folder, reason = line[1:-1].split(" ", 1)
            continue
        for name in line.split():
            for arch in BINS if "both-windows" in folder else ("",):
                path = str(Path(folder.replace("both-windows", arch)) / name)
                if path in files:
                    raise ValueError(f"清单重名 {path}")
                files[path] = reason
    if mesa:
        for path in ("lib/keainie/libvulkan_kosmickrisp.dylib", "lib/keainie/mesa/libEGL.1.dylib",
                     "lib/keainie/mesa/libgallium-26.3.3.dylib", DOC + "/licenses/MESA-LICENSE.rst"):
            files[path] = "ADR 0329，新版 OpenGL（Mesa 和它的驱动）"
    return files


def prepare(root):
    # runtime_registry::fingerprint 按纳秒认文件。tar 实现可以只留整秒，先对齐再登记。
    for folder in [root / "lib/wine" / arch for arch in BINS] + [root / "share/wine"]:
        for path in folder.iterdir():
            if path.is_file() and not path.is_symlink():
                seconds = path.stat().st_mtime_ns // 10**9
                os.utime(path, (seconds, seconds))


def check(root, mesa):
    wanted = inventory(mesa)
    actual = {}
    for path in root.rglob("*"):
        name = str(path.relative_to(root))
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            raise ValueError(f"不是普通文件或文件夹 {name}")
        if path.is_file():
            actual[name] = path.stat().st_size
            if not actual[name]:
                raise ValueError(f"空文件 {name}")
    if actual.keys() != wanted.keys():
        raise ValueError(f"缺 {sorted(wanted.keys() - actual.keys())}，多 {sorted(actual.keys() - wanted.keys())}")
    manifest = json.loads((root / "keainie-runtime.json").read_text())
    if (manifest["id"] != root.name or root.name != "keainie-base-" + manifest["version"]
            or manifest["kind"] != "base" or manifest["entry"] != "bin/keainie-base"
            or not os.access(root / manifest["entry"], os.X_OK)):
        raise ValueError("底座版本、目录或入口不对")
    for arch in BINS:
        system = root / "lib/wine" / arch
        if (system / "powershell.exe").read_bytes() != (system / "WindowsPowerShell/v1.0/powershell.exe").read_bytes():
            raise ValueError(f"{arch} 的两份 PowerShell 转交程序不一致")
    # 具体的指纹和登记内容由解包后的首次启动检查，见 test-package.sh。
    if not (root / SEED).read_bytes().startswith(b"KNFIRST1"):
        raise ValueError("随包种子文件头不对")
    print(f"清单相符：{len(actual)} 个文件，{sum(actual.values())} 字节")


def sizes(archive):
    # 只读目录项，不解出任何路径。两版顶层目录名不同。
    top = archive.name.removesuffix(".tar.xz")
    files = {}
    with tarfile.open(archive, "r|xz") as stream:
        for member in stream:
            if member.isdir():
                continue
            if not member.isfile() or not member.name.startswith(top + "/"):
                raise ValueError(f"异常条目 {member.name}")
            name = member.name[len(top) + 1:]
            if name in files or ".." in name.split("/") or name.startswith("/"):
                raise ValueError(f"异常路径 {name}")
            files[name] = member.size
    if not files:
        raise ValueError(f"空包 {archive}")
    return files


def compare(old, new):
    before, after = sizes(old), sizes(new)
    reasons = inventory(mesa=True)
    if after.keys() != reasons.keys():
        raise ValueError(f"新包和清单不一致 {sorted(after.keys() ^ reasons.keys())}")
    print("文件\t旧版字节\t新版字节\t变化\t用途")
    totals = Counter()
    for name in sorted(before.keys() | after.keys()):
        a, b = before.get(name, 0), after.get(name, 0)
        why = reasons.get(name, "本版移除")
        totals[why] += b - a
        print(name, a, b, b - a, why, sep="\t")
    for kind, a, b in (("下载", old.stat().st_size, new.stat().st_size),
                       ("解压", sum(before.values()), sum(after.values()))):
        print(f"{kind} {a} → {b}（{b-a:+} 字节）", file=sys.stderr)
    for reason, amount in totals.most_common():
        if amount:
            print(f"{amount:+} {reason}", file=sys.stderr)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(required=True, dest="command")
    sub.add_parser("prepare").add_argument("root", type=Path)
    audit = sub.add_parser("check")
    audit.add_argument("root", type=Path)
    audit.add_argument("--mesa", action="store_true")
    diff = sub.add_parser("compare")
    diff.add_argument("old", type=Path)
    diff.add_argument("new", type=Path)
    args = parser.parse_args()
    if args.command == "compare":
        compare(args.old, args.new)
    elif args.command == "check":
        check(args.root, args.mesa)
    else:
        prepare(args.root)


if __name__ == "__main__":
    try:
        main()
    except (OSError, KeyError, ValueError, tarfile.TarError) as error:
        sys.exit(str(error))
