# SPDX-License-Identifier: MIT
# 真 Windows 的 windows-2025.*。两种位数都要逐行相同，连同 END 一起查，不跳过鼠标或套接字。
import argparse
import difflib
import os
from pathlib import Path
import subprocess
import tempfile

parser = argparse.ArgumentParser()
parser.add_argument("base", type=Path)
parser.add_argument("ntdll", type=Path)
parser.add_argument("--compile-only", action="store_true")
args = parser.parse_args()
base, nt = args.base.resolve(), args.ntdll.resolve()
src = Path(__file__).resolve().parent
root = Path(tempfile.mkdtemp(dir=Path.cwd(), prefix="cw-"))
print(root, flush=True)
drive = root / "drive_c"
drive.mkdir()
env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_LOGGED="0",
           KEAINIE_HOME=str(root), KEAINIE_BASE_HOME=str(root), TMPDIR=str(root),
           KEAINIE_BASE_ONE_DISPLAY="1", KEAINIE_BASE_LANG="en-US")
env.pop("KEAINIE_BASE_STAGE", None)
failed = False
for arch in ("x86_64", "i686"):
    for name in ("conptystd", "ptyvt", "ptyvt2", "ptyscreen", "afunix", "stdgui", "conwin"):
        tag = f"{name}-{arch}"
        exe = drive / f"{tag}.exe"
        opts = {"conwin": ["-municode", "-ladvapi32", "-luser32"],
                "afunix": ["-lws2_32"], "stdgui": ["-lshell32"]}.get(name, ["-municode"])
        subprocess.run(["nice", f"{arch}-w64-mingw32-gcc", "-O2", "-static", src / f"{name}.c",
                        "-o", exe, *opts], env=env, check=True)
        if args.compile_only:
            print(exe.name)
            continue
        stdout, stderr = root / f"{tag}.txt", root / f"{tag}.log"
        with stdout.open("wb") as out, stderr.open("wb") as log:
            run = subprocess.run(["nice", base, "--ntdll-start", nt, exe], cwd=drive,
                                 stdin=subprocess.DEVNULL, stdout=out, stderr=log, env=env)
        if "别的进程往这个进程放不了句柄" in stderr.read_text(errors="replace"):
            raise SystemExit(f"跨进程放句柄失败，停在 {stderr}")
        # conwin 除了逐行数，还要按顺序检查关闭通知。原答案已经带 END。
        answer = {"stdgui": "windows-2025.txt", "conwin": "windows-2025-relative.tsv"}
        expected = (src / name / answer.get(name, "windows-2025.tsv")).read_text().splitlines()
        if name not in answer:
            expected.append("END")
        got = stdout.read_text(errors="replace").splitlines()
        ok = run.returncode == 0 and got == expected
        print(tag, "通过" if ok else "有差别", "退出码", run.returncode, flush=True)
        if not ok:
            failed = True
            print("\n".join(difflib.unified_diff(expected, got, "真 Windows", tag, lineterm="")))
raise SystemExit(int(failed))
