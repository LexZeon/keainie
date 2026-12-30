# SPDX-License-Identifier: MIT
# 文档「IDropTarget」「DragQueryPoint」。参数是底座、ntdll、探针，旧运行时另加 --stock。
# 屏幕点固定，客户区原点是 (120,110)。每次另建环境，程序开始只见 C: 和自己的 W:。
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

base, ntdll, exe = sys.argv[1:4]
stock = sys.argv[4:] == ["--stock"]
home = Path(os.environ["KEAINIE_HOME"]).resolve()
stage = Path(tempfile.mkdtemp(dir=home, prefix="drop-"))
print(stage, flush=True)
commands, out, log = (stage / name for name in ["in", "out", "log"])
commands.touch()
user_dir = tempfile.TemporaryDirectory(dir=home.parent, prefix="drop-user-")
user = Path(user_dir.name)
app = user / "bin" / "drop.exe"
app.parent.mkdir()
shutil.copyfile(exe, app)
# 单独的大缓存只用这一回。留下台子的 in、out 和 log。
prefix = tempfile.TemporaryDirectory(dir=stage)
links = Path(prefix.name) / "dosdevices"
links.mkdir(parents=True)
(links / "w:").symlink_to(app.parent)
one, two = (user / "docs" / name for name in ["一 1.txt", "second.txt"])
one.parent.mkdir()
one.touch()
two.touch()
third = user / "more" / "third.txt"
third.parent.mkdir()
third.touch()
# ADR 0327、真机 dragreal。先列深处的文件，再列上层的文件。两项从 Enter 起就该同盘。
nested = third.parent / "子目录" / "图 1.txt"
nested.parent.mkdir()
nested.touch()
bad = user / "private.txt"
bad.touch()
# ADR 0327，普通文件和链接混在一起，不能给链接指向的目录建盘。三处都只用这次的假家。
shortcut = one.parent / "文件链接"
shortcut.symlink_to(third)
redirect = one.parent / "目录链接"
redirect.symlink_to(third.parent)


def wait_for(path, text, seconds=5):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        if path.exists() and text in path.read_text(errors="replace"):
            return
        if child.poll() is not None:
            break
        time.sleep(.03)
    raise AssertionError((text, log.read_text(), out.read_text() if out.exists() else ""))


with log.open("w") as output:
    child = subprocess.Popen(["nice", base, "--ntdll-start", ntdll, str(app)], stdout=output,
                             env=dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_STAGE=str(stage),
                                      HOME=str(user), KEAINIE_BASE_HOME=str(links.parent)))
wait_for(log, "ready", 45)
commands.write_text(f'tree\ndrag 150 153 "{one}"\ndragleave\ndrop 150 153 "{one}" "{bad}"\n')
wait_for(out, "effect 0\n.\n")
assert sorted(p.name for p in links.iterdir()) == ["w:"]
refused = [f'drag 505 140 "{shortcut}"', "dragleave", f'drop 150 153 "{one}" "{shortcut}"',
           f'drop 150 153 "{redirect}"', f'drop 150 153 "{redirect / third.name}"']
with commands.open("a") as stream:
    print(*refused, sep="\n", file=stream)
wait_for(out, refused[-1] + "\neffect ")
after_links = sorted(p.name for p in links.iterdir())
lines = [f'drop 150 153 "{one}" "{two}"', "key a2 down", "wait 100", f'drag 505 140 "{one}"',
         f'drag 510 150 "{one}"', f'drag 560 150 "{one}"', "dragleave", "key a2 up", "wait 100",
         f'drop 333 165 "{one}" "{nested}" "{third}"', f'drop 660 260 "{one}"']
with commands.open("a") as stream:
    print(*lines, sep="\n", file=stream)
wait_for(out, lines[-1] + "\neffect 0\n.\n")
print(out.read_text(), flush=True)
top = next(s.split()[1] for s in out.read_text().splitlines() if s.startswith("window ") and "[DropStage]" in s)
with commands.open("a") as stream:
    print("close", top, file=stream)
assert child.wait(timeout=5) == 0
print(log.read_text(), flush=True)
assert after_links == ["w:"], after_links
assert [s for s in out.read_text().splitlines() if s.startswith("effect")] == [
    f"effect {n}" for n in [1, 0, 0, 0, 0, 0, 1, 1, 4, 0, 1, 0]]
first = r"[Y:\一 1.txt] open=1"
inner = r"[X:\子目录\图 1.txt] open="
last = r"[X:\third.txt] open="
keys = 1 if stock else 9
expected = [
    "ready",
    rf"wm legacy=1 30 43 client=1 files=2 {first} [Y:\second.txt] open=1",
    f"enter 505 140 keys={keys} effect=7->1 files=1 {first}",
    f"over 505 140 keys={keys} effect=7->1",
    f"over 510 150 keys={keys} effect=7->4",
    f"over 560 150 keys={keys} effect=7->0",
    "leave",
    f"enter 333 165 keys=1 effect=7->1 files=3 {first} {inner}0 {last}0",
    "over 333 165 keys=1 effect=7->1",
    f"drop 333 165 keys={int(stock)} effect=1->1 files=3 {first} {inner}1 {last}1",
] + (["leave"] if stock else [])
got = log.read_text().splitlines()
assert got == expected, (got, expected)
assert (links / "y:").resolve() == one.parent and (links / "x:").resolve() == third.parent
assert sorted(p.name for p in links.iterdir()) == ["w:", "x:", "y:"]
print("drop-stage OK", "stock" if stock else "0069")
