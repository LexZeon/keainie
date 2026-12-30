# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0349。临时系统目录按 trash.py 的办法摆，原运行时不动。
import os
import plistlib
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def set_attr(path, name, value):
    subprocess.run(["xattr", "-wx", name, value.hex(), path], check=True)


base, rt, build, *probes = map(Path, sys.argv[1:])
work = Path.cwd() / "target-cx"


def newer(built, item):
    """没单独编过的用运行时里的"""
    return built if built.exists() else item


with tempfile.TemporaryDirectory(dir=work, prefix="open-") as tmp:
    root = Path(tmp)
    wine = root / "lib/wine"
    wine.mkdir(parents=True)
    (root / "share").symlink_to(rt.resolve() / "share")
    for src in (rt.resolve() / "lib/wine").iterdir():
        dest = wine / src.name
        if src.name not in ("x86_64-windows", "i386-windows"):
            dest.symlink_to(src)
            continue
        dest.mkdir()
        for item in src.iterdir():
            out = dest / item.name
            if item.name in ("shell32.dll", "mshtml.dll"):
                shutil.copyfile(newer(build / "dlls" / item.stem / src.name / item.name, item), out)
            elif item.name in ("regsvr32.exe", "ntdll.dll"):
                shutil.copyfile(item, out)
            else:
                out.symlink_to(item)
    for probe in probes:
        home = root / probe.stem
        c = home / "base/drive_c"
        files = c / "cases"
        files.mkdir(parents=True)
        share = home / "share"
        share.mkdir()
        links = home / "base/dosdevices"
        links.mkdir()
        (links / "s:").symlink_to(share)
        pdf = files / "report.PDF"
        pdf.write_bytes(b"%PDF-1.4\n")
        quarantine = b"0081;12345678;test;"
        set_attr(pdf, "com.apple.quarantine", quarantine)
        (files / "a.png").write_bytes(b"\x89PNG\r\n\x1a\n")
        (files / "a.zip").write_bytes(b"PK\x05\x06")
        (files / "a.mp4").write_bytes(b"\0\0\0\x18ftypmp42")
        (share / "中文 空格.docx").write_bytes(b"PK\x03\x04")
        for ext in ("command", "sh", "dmg", "pkg", "terminal", "webloc", "scpt", "url"):
            (files / ("run." + ext)).write_bytes(b"file:///bad.app")
        (files / "run.webloc").write_bytes(plistlib.dumps({"URL": "file:///bad.app"}))
        (files / "bad.app").mkdir()
        for name in ("exec", "alias", "hidden", ".secret", "pair", "bad.app/a"):
            (files / (name + ".pdf")).write_bytes(pdf.read_bytes())
        (files / "exec.pdf").chmod(0o654)
        os.chflags(files / "hidden.pdf", 0x8000)  # chflags(2) UF_HIDDEN
        set_attr(files / "alias.pdf", "com.apple.FinderInfo", bytes(8) + b"\x80" + bytes(23))
        (files / "renamed.pdf").write_bytes(b"#!/bin/sh\n")
        (files / "pe.pdf").write_bytes(b"MZ")
        (files / "mach.pdf").write_bytes(b"\xcf\xfa\xed\xfe")
        (files / "link.pdf").symlink_to(pdf)
        (files / "through").symlink_to(files)
        os.link(files / "pair.pdf", files / "other.pdf")
        shutil.copyfile(probe, c / "probe.exe")
        env = dict(os.environ, KEAINIE_HOME=str(home), KEAINIE_BASE_HOME=str(home / "base"),
                   KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_OPEN_TEST="1",
                   KEAINIE_BASE_TRASH_TEST="", TMPDIR=str(root))
        cmd = [base, "--ntdll-start", wine / "x86_64-windows/ntdll.dll"]
        print(probe.name, flush=True)

        def run(exe, args, expected):
            result = subprocess.run([*cmd, c / exe, *args], env=env, stderr=subprocess.PIPE, text=True)
            lines = result.stderr.splitlines()
            for line in lines:
                if not line.startswith("workspace "):
                    print(line, flush=True)
            got = [line for line in lines if line.startswith("workspace ")]
            want = [f'workspace {action} "{path}"' for action, path in expected]
            assert got == want, (got, want)
            result.check_returncode()
            print(exe, args, "动作", len(got), flush=True)

        pic = files / "a.png"
        doc = share / "中文 空格.docx"
        run("probe.exe", [], [("Document", pdf), ("Document", pic), ("Folder", files),
                             ("Document", files / "a.zip"), ("Document", doc), ("Document", files / "a.mp4"),
                             ("Document", pic), ("Select", pdf), ("Select", pdf), ("Select", pic), ("Choose", pdf),
                             ("Choose", pic), ("Choose", doc), ("Select", files / "run.command")])
        arch = "x86_64-windows" if "64" in probe.name else "i386-windows"
        for app in ("start", "explorer"):
            shutil.copyfile(build / "programs" / app / arch / (app + ".exe"), c / (app + ".exe"))
        run("start.exe", ["/wait", r"C:\cases\a.png"], [("Document", pic)])
        run("explorer.exe", [r"/select,C:\cases\report.PDF"], [("Select", pdf)])
        run("explorer.exe", [r"/select,S:\中文 空格.docx"], [("Select", doc)])
        run("explorer.exe", [r"C:\cases"], [("Folder", files)])
        env["KEAINIE_BASE_OPEN_TEST"] = "cancel"
        run("probe.exe", ["cancel"], [])
        env["KEAINIE_BASE_OPEN_TEST"] = ""
        run("probe.exe", ["empty"], [])
        del env["KEAINIE_BASE_OPEN_TEST"]
        run("probe.exe", ["headless"], [])
        actual = subprocess.check_output(["xattr", "-px", "com.apple.quarantine", pdf], text=True)
        assert bytes.fromhex(actual) == quarantine
        print("隔离标记未变", flush=True)
print("PASS")
