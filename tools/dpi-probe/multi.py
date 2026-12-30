# SPDX-License-Identifier: MIT
"""在仓库根用本地 rt 和编好的 x86_64 底座跑 multi.c。只用无窗口台子。"""
import os
import shutil
from pathlib import Path
import subprocess
import tempfile

root = Path.cwd()
target = root / "target-cx"
build = target / "x86_64-apple-darwin/debug"
runtime = root / "rt"
nt = runtime / "lib/wine/x86_64-windows/ntdll.dll"
failed = False
with tempfile.TemporaryDirectory(dir=target, prefix="multi-") as tmp:
    folder = Path(tmp)
    shutil.copy(build / "keainie-base", folder)
    (folder / "libbase_host.dylib").symlink_to(build / "libbase_host.dylib")
    newest = max(build.glob("build/base-host/*/out/winemac.so"), key=lambda p: p.stat().st_mtime)
    for lib in newest.parent.glob("*.so"):
        (folder / lib.name).symlink_to(lib)
    for arch in ("x86_64", "i686"):
        exe = folder / f"{arch}.exe"
        subprocess.run([f"{arch}-w64-mingw32-gcc", "-Wall", "-Wextra", "-Werror", "-O2",
                        "tools/nt-answers/multi.c", "-luser32", "-lgdi32", "-o", exe], check=True,
                       env=dict(os.environ, TMPDIR=tmp))
        for layout in ("1,2", "2,1", "left-up"):
            with tempfile.TemporaryDirectory(dir=folder) as stage:
                print(arch, layout, flush=True)
                commands = Path(stage) / "in"
                commands.touch()
                env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1",
                           KEAINIE_BASE_TEST_DISPLAYS=layout, KEAINIE_BASE_STAGE=stage,
                           KEAINIE_HOME=stage, KEAINIE_BASE_HOME=f"{stage}/base",
                           KEAINIE_BASE_RT=str(runtime), TMPDIR=stage)
                with subprocess.Popen([folder / "keainie-base", "--ntdll-start", nt, exe, "--stage", layout],
                                      env=env, stdout=subprocess.PIPE, text=True) as run:
                    complete = False
                    for line in run.stdout:
                        print(line, end="", flush=True)
                        if line.startswith("result errors=0 "):
                            complete = True
                        if line.startswith("screens ") or line == "resume\n":
                            with commands.open("a") as stream:
                                stream.write(line)
                    failed |= run.wait() != 0 or not complete
raise SystemExit(int(failed))
