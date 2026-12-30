# SPDX-License-Identifier: LGPL-2.1-or-later
"""据 keep 第十七段和微软 MoveFileExW、ReadFile。在本卷单测跨盘复制的收尾。
先照研究记录编 base-host 和 kernelbase。只在临时副本中代答跨卷、安排换稿，不往发行补丁放开关。
"""
from pathlib import Path
import os
import subprocess
import sys
import tempfile

ROOT = Path.cwd()
SOURCE = ROOT / "wine/src/dlls/kernelbase/file.c"
BUILD = ROOT / "wine/build"
ARCHES = {"x86_64": "x86_64", "i386": "i686"}


def fixture(code):
    rename = "status = NtSetInformationFile( source_handle, &io, rename_info, size, FileRenameInformation );"
    write = "p += res;\n            count -= res;"
    swap = r"""
        if (!MoveFileExW( source, L".\\mc-saved", 0 ) ||
            !MoveFileExW( L".\\mc-next", source, 0 )) return FALSE;
"""
    flush = "move->write_through && !FlushFileBuffers( h2 )"
    if code.count(rename) != 1 or code.count(write) != 1 or code.count(flush) != 1:
        raise ValueError("改名或复制入口有变化，先核对换稿位置")
    # 真机 NtFlushBuffersFile/read_only。只在这一题把要刷的句柄换成只读的源句柄，
    # 核对 NT 的拒绝一路交回 MoveFileExW，普通跨卷复制仍刷真正的目标。
    code = code.replace(flush, r'''move->write_through &&
            !FlushFileBuffers( !wcscmp( dest, L".\\mc-through-deny" ) ? h1 : h2 )''')
    # 只限题中相对路径。用同盘的普通改名摆好新旧两稿。两题分别在开读之前和写完首块时换稿。
    code = code.replace(rename, r"""if (!wcscmp( source, L".\\mc-src" ) && (flag & MOVEFILE_COPY_ALLOWED))
    {
        status = STATUS_NOT_SAME_DEVICE;
        if (!wcscmp( dest, L".\\mc-early" ))
        {""" + swap + r"""
        }
    }
    else """ + rename)
    return code.replace(write, write + r"""
            if (!wcscmp( dest, L".\\mc-swap" ) && GetFileAttributesW( L".\\mc-next" ) != INVALID_FILE_ATTRIBUTES)
            {""" + swap + r"""
            }
            /* 只代替重新查找的路径，原写句柄照常写到末尾。 */
            if (!wcscmp( dest, L".\\mc-out" )) dest = L".\\mc-redirect";""")


def build(work, code, original):
    # 沿用原构建的编译选项和其他目标。临时运行时只换这两份 DLL。
    runtime = work / "rt"
    source = work / "file.c"
    source.write_text(code)
    make = (BUILD / "Makefile").read_text().replace(str(SOURCE), str(source))
    targets = []
    for arch in ARCHES:
        folder = f"lib/wine/{arch}-windows"
        out = runtime / folder
        out.mkdir(parents=True)
        for item in (original / folder).iterdir():
            if item.name == "ntdll.dll":
                os.link(item, out / item.name)
            elif item.name != "kernelbase.dll":
                (out / item.name).symlink_to(item)
        for name in ("file.o", "kernelbase.dll"):
            make = make.replace(f"dlls/kernelbase/{arch}-windows/{name}", str(out / name))
        targets.append(out / "kernelbase.dll")
    for name in ("share", "lib/wine/x86_64-unix"):
        (runtime / name).symlink_to(original / name)
    (work / "Makefile").write_text(make)
    subprocess.run(["make", "-s", "-j", "3", "-f", work / "Makefile", *targets], cwd=BUILD, check=True)
    return runtime


def verify(mode, lines):
    # 本地回归条件。真机还没答的失败残稿、换稿错误号不计分，单列在 questions.md。
    expected = {
        "copy": (1, "old", "old"),
        "first": (0, "old", None),
        "late": (0, "old", None),
        "two": (0, "old", None),
    }
    if mode == "--fixture":
        expected.update({
            "move": (1, "-", "old"),
            "empty": (1, "-", "empty"),
            "ro": (1, "-", "old.ro"),
            "over": (1, "-", "old"),
            "exists": (0, "old", "new"),
            "locked": (0, "old", None),
            "partial": (0, "old", None),
            "write": (0, "old", None),
            "link": (1, "-", "old.ro"),
            "through": (1, "-", "old"),
            "through-lock": (0, "old", None),
            "through-deny": (0, "old", "old"),
            "swap": (1, "new.ro", "old"),
            "early": (0, "new.ro", "new"),
            "symbolic": (1, "-", "old"),
            "out": (1, "old", "old"),
            "edit-source": (1, "edited", "old"),
            "edit-target": (1, "old", "edited"),
            "edit-through": (1, "old", "edited"),
        })
    for line in lines:
        label, *items = line.split()
        name = label.removeprefix("MC/")
        ok, src, dst = expected.pop(name)
        row = dict(item.split("=") for item in items)
        saved = "old" if name in ("early", "swap") else "-"
        alias = {"link": "old.ro", "symbolic": "old"}.get(name, "-")
        if (row["ok"] != str(ok) or (int(row["err"]) == 0) != bool(ok)
                or row["src"] != src or (dst is not None and row["dst"] != dst)
                or row["saved"] != saved or row["alias"] != alias):
            raise ValueError(line)
        # ADR 0242 的字节锁冲突要传到调用者，不能让收尾清掉。
        if name in ("first", "late", "two", "locked", "partial", "write", "through-lock") and row["err"] != "33":
            raise ValueError(line)
        if name.startswith("edit-") and (row["tried"], row["edit"], row["restore"]) != ("1", "0", "0"):
            raise ValueError(line)
        if name == "through-deny" and row["err"] != "5":
            raise ValueError(line)
    if expected:
        raise ValueError(f"缺题 {list(expected)}")
    print(f"{len(lines)} 行通过", flush=True)


def run(base, work, runtime, mode):
    for arch in ARCHES.values():
        program = work / f"{arch}.exe"
        subprocess.run([f"{arch}-w64-mingw32-gcc", "-std=c11", "-O1", "-static", "-municode",
                        "-Wall", "-Wextra", "-Werror", "tools/nt-answers/two-files/move-copy-locks.c",
                        "-o", program], check=True)
        with tempfile.TemporaryDirectory(dir=work) as home:
            env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1",
                       KEAINIE_HOME=home, TMPDIR=home, KEAINIE_BASE_RT=str(runtime))
            for name in ("KEAINIE_BASE_HOME", "KEAINIE_BASE_BATCH"):
                env.pop(name, None)
            if mode == "--fixture":
                (Path(home) / "mc-point").symlink_to("mc-alias")
            result = subprocess.run(["timeout", "--foreground", "35", base, "--ntdll-start",
                                     runtime / "lib/wine/x86_64-windows/ntdll.dll", program, mode],
                                    cwd=home, env=env, text=True, stdout=subprocess.PIPE)
            print(arch, mode, flush=True)
            print(result.stdout, end="", flush=True)
            result.check_returncode()
            verify(mode, result.stdout.splitlines())


if __name__ == "__main__":
    base, runtime = map(Path, sys.argv[1:])
    with tempfile.TemporaryDirectory(dir=ROOT / "target-cx") as name:
        work = Path(name)
        os.environ["TMPDIR"] = name
        run(base, work, runtime, "--copy")
        run(base, work, build(work, fixture(SOURCE.read_text()), runtime), "--fixture")
