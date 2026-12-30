# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0344。每轮各建一个新环境。COM 从系统目录装库，另摆一份系统目录，原运行时保持原样。
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

batch = sys.argv[1:2] == ["--batch"]
base, ntdll, probe, dll, *wow = map(Path, sys.argv[2:] if batch else sys.argv[1:])
work = Path.cwd() / "target-cx"
work.mkdir(exist_ok=True)


def check_batch(output, files):
    # ADR 0344 第三条。按题目预先排好的顺序核对两头，不能用程序自己报的中止位推测文件去向。
    stops = {f"{kind}{n}": n for kind in ("sh", "queue", "array") for n in range(4)}
    stops.update(warn=2, recycle=2, record=2, veto=2, offline=2)
    kept, saved = set(), set()
    rows = output.splitlines()
    assert len(rows) == len(stops) + 1 and rows[-1] == "END", output
    for (label, stop), row in zip(stops.items(), rows):
        last = stop - 1 if stop else 3
        for i in range(1, 4):
            (saved if i <= last else kept).add(f"{label}-{i}.txt")
        expected = [label]
        if label.startswith("sh") or label == "warn":
            expected.append("result=00000075" if stop else "result=00000000")
        else:
            # 补丁 0391。排好队还没动文件。第二项回调拒绝时不执行这一项，也不能报成功。
            result = "80004004" if label == "veto" else "800704c7" if stop else "00000000"
            expected.append("queued=7")
            for i in range(1, last + 1):
                expected.extend([f"pre={i}", f"post={i}/00000000"])
            if stop:
                expected.append(f"pre={stop}")
                if label != "veto":
                    expected.append(f"post={stop}/{result}")
            expected.extend([f"finish={result}", f"result={result}", "query=00000000"])
        mask = sum(1 << i for i in range(last, 3))
        expected.extend([f"aborted={int(bool(stop))}", "setup=00000000", f"left={mask}"])
        assert row.split() == expected, (row, expected)
    # 最后一题的第二次 PreDeleteItem 已把 bin 改名为 paused。不能重建 bin。
    trash = files / "paused"
    assert trash.is_dir() and not trash.is_symlink()
    for folder, names in ((files, kept), (trash, saved)):
        actual = {p.name for p in folder.iterdir()}
        if folder == files:
            actual.remove("paused")
        assert actual == names, (folder, actual ^ names)
        for name in names:
            path = folder / name
            assert not path.is_symlink() and path.read_bytes() == name.encode("utf-16-le"), path
    print(f"batch {len(stops)} kept={len(kept)} saved={len(saved)}")


def batches(cmd, env, files, trash):
    # ADR 0344：只回收失败项之前的文件。顺序故意和文件名排序不同。
    expected = {files: {}, trash: {}}
    for kind in ("shell", "item", "array"):
        for stop in range(4):
            for index, letter in enumerate("zamr"):
                name = f"{kind}-{stop}-{letter}"
                path = files / name
                path.write_text(name)
                # r 是解除占用后单独交给同一个 COM 对象的新请求，旧接口不动它。
                moved = index < stop or (letter == "r" and kind != "shell")
                expected[trash if moved else files][name] = (path.stat().st_ino, name)
    result = subprocess.run([*cmd, "batch"], env=env)
    for directory, wanted in expected.items():
        actual = {p.name: (p.lstat().st_ino, p.read_text()) for p in directory.iterdir()}
        if actual != wanted:
            raise AssertionError((directory, wanted.items() - actual.items(), actual.items() - wanted.items()))
    result.check_returncode()
    print(f"batch kept={len(expected[files])} recycled={len(expected[trash])}", flush=True)


def run(case, home):
    c = home / "base/drive_c"
    files = c / "cases"
    files.mkdir(parents=True)
    mapped = home / "share"
    mapped.mkdir()
    links = home / "base/dosdevices"
    links.mkdir()
    (links / "s:").symlink_to(mapped)
    if case == "callbacks":
        files = files / ("batch32" if wow else "batch64")
        trash = files / "bin"  # 题目自己建，只有这个新目录可以在回调里挪走
    else:
        trash = c / "bin"
        trash.mkdir()
    shutil.copyfile(probe, c / "probe.exe")

    env = dict(os.environ, KEAINIE_HOME=str(home), KEAINIE_BASE_HOME=str(home / "base"),
               KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1",
               KEAINIE_BASE_TRASH_TEST=str(trash), TMPDIR=str(home))
    cmd = [base, "--ntdll-start", ntdll, c / "probe.exe"]
    print(case, home, flush=True)
    if case == "callbacks":
        result = subprocess.run([*cmd, "--base"], env=env, stdout=subprocess.PIPE, text=True)
        print(result.stdout, end="", flush=True)
        result.check_returncode()
        check_batch(result.stdout, files)
        return
    if case == "batch":
        return batches(cmd, env, files, trash)
    if case == "bench":
        times = []
        for _ in range(12):
            start = time.monotonic()
            subprocess.run([*cmd, "start"], env=env, check=True)
            times.append((time.monotonic() - start) * 1000)
        print("start first %.2f ms median(11) %.2f ms" % (times[0], statistics.median(times[1:])), flush=True)
        for i in range(1000):
            (files / f"small{i}").write_bytes(b"x")
        subprocess.run([*cmd, case], env=env, check=True)
        assert not any(files.iterdir()) and len(list(trash.iterdir())) == 1000
        return
    names = ["file", "ro", "item", "array", "menu", "default", "shared"]
    for name in names + ["direct", "busy", "permanent"]:
        (files / name).write_text(name)
    (files / "folder").mkdir()
    (files / "folder/data").write_text("target")
    (files / "link").symlink_to("folder")
    (files / "ro").chmod(0o444)
    (mapped / "中文🌲").write_text("mapped")
    (trash / "file").write_text("original")
    # 同一条映射盘路径，分别模拟外接盘无回收目录、网络盘不提供回收、目录不可写。
    if case == "external":
        env["KEAINIE_BASE_TRASH_TEST"] = str(c / "missing")
    elif case == "network":
        env["KEAINIE_BASE_TRASH_TEST"] = ""
    elif case == "permission":
        trash.chmod(0o555)
    fail = case != "ok"
    try:
        subprocess.run([*cmd, "deny" if fail else "ok"], env=env, check=True)
    finally:
        trash.chmod(0o755)
    assert (files / "busy").read_text() == "busy" and not (files / "direct").exists()
    assert not (files / "permanent").exists()
    assert (trash / "file").read_text() == "original"
    dest = files if fail else trash
    assert (dest / "folder/data").read_text() == "target"
    assert os.readlink(dest / "link") == "folder"
    assert ((mapped if fail else trash) / "中文🌲").read_text() == "mapped"
    if fail:
        assert all((files / n).read_text() == n for n in names)
        assert len(list(trash.iterdir())) == 1
    else:
        assert {p.name for p in files.iterdir()} == {"busy"} and not any(mapped.iterdir())
        assert sorted(p.read_text() for p in trash.iterdir() if p.is_file()) == sorted(names + ["original", "mapped"])


with tempfile.TemporaryDirectory(dir=work, prefix="trash-rt-") as rt:
    # 系统目录按 ntdll 的实际位置选，库和数据沿用原运行时，不往里面写。
    source = ntdll.resolve().parent
    root = Path(rt)
    system = root / "lib/wine" / source.name
    system.mkdir(parents=True)
    (root / "share").symlink_to(source.parents[2] / "share")
    # 32 位探针也用 64 位 ntdll 起底座，另给 SysWOW64 摆 32 位的 shell32。
    replacements = {source.name: dll}
    if wow:
        replacements["i386-windows"] = wow[0]
    for sibling in source.parent.iterdir():
        directory = system.parent / sibling.name
        if sibling.name not in replacements:
            directory.symlink_to(sibling)
            continue
        directory.mkdir(exist_ok=True)
        for item in sibling.iterdir():
            dest = directory / item.name
            if item.name == "shell32.dll":
                shutil.copyfile(replacements[sibling.name], dest)
            elif item.name in ("regsvr32.exe", "ntdll.dll"):
                shutil.copyfile(item, dest)
            else:
                dest.symlink_to(item)
    ntdll = system / "ntdll.dll"
    for test in (["callbacks"] if batch else ["batch", "ok", "external", "network", "permission", "bench"]):
        with tempfile.TemporaryDirectory(dir=work, prefix="trash-") as folder:
            run(test, Path(folder))
print("PASS")
