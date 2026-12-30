#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""按问题单顺序生成独立 C 源、两种位数的 exe 和离线 cmd。不运行 Windows 程序。"""
import argparse
from pathlib import Path
import re
import subprocess
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
ARCH = {64: "x86_64", 32: "i686"}
# 没有斜线的沿用原题。每个参数字符串单独启动，不能让前一个失败吃掉后面的答案。
LABELS = tuple(f"{a}{w}{ok}" for a in range(4) for w in range(2) for ok in range(2))
PAPERS = [
    ("postmask", "user32"),
    ("askpack/pick", "user32"),
    ("eventpair", "ntdll"),
    ("askpack/names", "ntdll"),
    ("askpack/views", "advapi32"),
    ("askpack/overwrite", ""),
    ("askpack/patterns", ""),
    ("handsbatch", "user32"),
    ("handsdlg", "user32"),
    ("pipequota", ""),
    ("askpack/classes", ""),
    ("listpage", ""),
    ("askpack/tcp", "ws2_32"),
    ("two-files/watchroom", ""),
    ("askpack/watch", ""),
    ("reframe", "user32"),
    ("askpack/space", ""),
    ("askpack/links", "ntdll"),
    ("owndc", "gdi32 user32"),
    ("askpack/messages", ""),
    ("askpack/locale", ""),
    ("dirshare", "ntdll"),
    ("forcemin", "user32"),
    ("askpack/label", "comctl32 user32"),
    ("stretchclip", "gdi32"),
    ("ddbrows", "gdi32"),
    ("transmono", "gdi32 msimg32"),
    ("blendempty", "gdi32"),
    ("extregion", "gdi32"),
    ("askpack/hidden", ""),
    ("linkcount", "ntdll"),
    ("namelen", "ntdll"),
    ("askpack/volume", "ntdll"),
    ("netdns", "dnsapi"),
    ("dibscans", "gdi32"),
    ("askpack/siblings", "gdi32 user32"),
    ("askpack/frames", "user32"),
    ("askpack/unichar", "user32"),
    ("askpack/pad", "user32"),
    ("askpack/alias", "advapi32"),
]
ARGS = {"owndc": ("--class",), "label": LABELS,
        "unichar": tuple(f"{ch}{n}" for ch in "AW" for n in range(6))}


def source(path, entry=True):
    # 只展开仓库自有的引号包含。系统头仍由 MinGW 提供，答案包不带 SDK 或构建机路径。
    path = path.resolve()
    path.relative_to(ROOT)
    text = path.read_text(encoding="utf-8")
    if entry:
        # 在展开之前只改本卷入口，保留各个被包含小题自己的 main 宏。
        signatures = re.findall(r"^int main\((void|int argc, char \*\*argv)\)", text, re.M)
        if len(signatures) != 1:
            raise ValueError(path.name)
        args = signatures[0]
        text = text.replace(f"int main({args})", f"static int paper_main({args})", 1)
        call = "" if args == "void" else "argc, argv"
        text += f"""
// 即使重定向到文件也逐行交卷。返回码由外层 cmd 另存，崩溃也能对号。
int main({args})
{{
    if (setvbuf(stdout, NULL, _IONBF, 0)) return 120;
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    int status = paper_main({call});
    return ferror(stdout) ? 121 : status;
}}
"""
    return re.sub(r'^#include "([^"]+)"$', lambda m: source(path.parent / m[1], False), text, flags=re.M)


def runner(runs):
    # 每卷独用新目录，TEMP、TMP 也在这个目录内。已有同名目录就停，不覆盖旧答案。
    lines = ["@echo off", "setlocal EnableExtensions DisableDelayedExpansion",
             'pushd "%~dp0" || exit /b 1', "mkdir answers || exit /b 2",
             "mkdir work || exit /b 3", "set failed=0", "set errorlevel="]
    for tag, exe, args in runs:
        if not re.fullmatch("[A-Za-z0-9 _,.-]*", args):
            raise ValueError(args)
        lines += [f"echo {tag}", f"mkdir work\\{tag} || exit /b 4",
                  f"pushd work\\{tag} || exit /b 5", 'set "TEMP=%CD%"', 'set "TMP=%CD%"',
                  f"..\\..\\{exe} {args} >..\\..\\answers\\{tag}.txt 2>..\\..\\answers\\{tag}.err",
                  'set "rc=%errorlevel%"', "popd", f">>answers\\status.tsv echo {tag}\t%rc%",
                  'if not "%rc%"=="0" set failed=1']
    return "\r\n".join(lines + ["popd", "exit /b %failed%", ""])


def instructions():
    # 只带本批题名、编译选项和运行说明。未核过的旧题、目录外的文件不入包。
    lines = ["Keainie 真 Windows 补题", "",
             "在一次性英文 Windows Server 2025 桌面，用普通账号在本地非压缩 NTFS 的新目录解压。",
             "选短的 ASCII 路径，保持桌面无遮挡。第 36 卷要现有 100% 缩放。不要为做题改设置。",
             "在 cmd 运行 run.cmd。会依次启动两种位数，部分会显示测试窗口。不要碰键盘、鼠标。",
             "结束只交 answers 目录，连同非零退出码、空文件一起保留。另记系统版本、缩放、",
             "是否有 IPv6、卷名是否至少七个字、8.3 名和长路径开关。不交卷名、机器名或账号。",
             "再次做题请重新解压到空目录。每行一个样本，多种参数独立启动。", "",
             "可用 MinGW-w64 -std=c11 -O1 -static 从 src 逐份重编。24 的 v6 加对应位数",
             "windres 生成的 labelgone.rc 对象。以下依次为题号、链接选项、每次启动的参数。"]
    for i, (name, libs) in enumerate(PAPERS, 1):
        stem = Path(name).name
        flags = " ".join("-l" + lib for lib in libs.split()) or "无"
        args = " / ".join(ARGS.get(stem, ("无",)))
        lines.append(f"q{i:02d}-{stem}\t{flags}\t{args}")
    return ("\r\n".join(lines) + "\r\n").encode("utf-8-sig")


def build(out, sources_only=False):
    out.mkdir(parents=True, exist_ok=True)
    src = out / "src"
    src.mkdir(exist_ok=True)
    runs = []
    members = []
    cmd = out / "run.cmd"
    if not sources_only:
        # 上次编过的目录可以复用，不能让中途出错的半包冒充完整的新包。
        cmd.write_bytes(b"@echo Build incomplete\r\n@exit /b 1\r\n")
    rc = src / "labelgone.rc"
    rc.write_bytes((ROOT / rc.name).read_bytes())
    members.append(rc)
    for rank, (name, libs) in enumerate(PAPERS, 1):
        stem = Path(name).name
        paper = f"q{rank:02d}-{stem}"
        c = src / (paper + ".c")
        c.write_text(source(ROOT / (name + ".c")), encoding="utf-8")
        members.append(c)
        for bits, arch in ARCH.items():
            tool = arch + "-w64-mingw32-"
            for version in (["", "-v6"] if stem == "label" else [""]):
                tag = f"{paper}-{bits}{version}"
                exe = tag + ".exe"
                extra = []
                if version and not sources_only:
                    obj = src / f"label{bits}.o"
                    subprocess.run([tool + "windres", str(rc), str(obj)], check=True)
                    extra.append(str(obj))
                if not sources_only:
                    subprocess.run([tool + "gcc", "-std=c11", "-O1", "-static", "-s", "-Wall", "-Wextra",
                                    "-Werror", "-o", str(out / exe), str(c), *extra,
                                    *["-l" + lib for lib in libs.split()]], check=True)
                    members.append(out / exe)
                    if extra:
                        obj.unlink()
                args = ARGS.get(stem, ("",))
                for arg in args:
                    runs.append((tag + ("-" + arg if len(args) > 1 else ""), exe, arg))
        print(paper, flush=True)
    if not sources_only:
        cmd.write_bytes(runner(runs).encode("ascii"))
        # 只收本次列出的文件，重打包不能顺带卷走旧答、临时目录或本机路径。
        with zipfile.ZipFile(out / "askpack.zip", "w", zipfile.ZIP_DEFLATED) as package:
            package.writestr("README.txt", instructions())
            for path in [cmd, *members]:
                package.write(path, path.relative_to(out))
        print(f"{len(PAPERS)} 份，{len(set(r[1] for r in runs))} 个程序，{len(runs)} 次独立启动")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--sources-only", action="store_true", help="只生成独立源码")
    options = parser.parse_args()
    build(options.out, options.sources_only)
