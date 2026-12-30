# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0350、微软 OPENFILENAME、CommDlgExtendedError、OnFileOk、SHGetPathFromIDListW。
# make -f base/tests/panels.mk pe。运行项目自己的手测题，选择由宿主给，预期的 Windows 名字另给题目。
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

target = Path.cwd() / "target-cx"
base = target / "x86_64-apple-darwin/debug/keainie-base"
ntdll = Path.cwd() / "rt/lib/wine/x86_64-windows/ntdll.dll"


def units(text):
    return len(text.encode("utf-16-le")) // 2


def test(root, arch):
    home = root / "managed"
    c = home / "base/drive_c"
    links = home / "base/dosdevices"
    folder = c / "cases"
    outside = root / "outside"
    for path in (root / "user", folder, links, outside):
        path.mkdir(parents=True)
    shutil.copyfile(target / f"panels-{arch}.exe", c / "probe.exe")
    env = dict(os.environ, HOME=str(root / "user"), TMPDIR=str(root), KEAINIE_HOME=str(home),
               KEAINIE_BASE_HOME=str(home / "base"), KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1")
    count = 0
    seen = set()

    def run(mode, picks, paths, expected, *options):
        nonlocal count
        cmd = [base, "--ntdll-start", ntdll, c / "probe.exe", mode, *options, "--check", *paths]
        env["KEAINIE_BASE_PANEL_TEST"] = "\n".join(map(str, picks))
        result = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=20)
        for line in result.stderr.splitlines():
            if line not in seen:
                print(line, flush=True)
                seen.add(line)
        got = [line.rstrip() for line in result.stdout.splitlines()]
        # 微软 IFileDialog::GetResult 只保证成功选择后可取。取消后不能拿到旧结果，具体失败码待问。
        if result.returncode or len(got) != len(expected) + 1 or got[-1] != "PASS" or not all(
            re.fullmatch(pattern, line) for pattern, line in zip(expected, got)
        ):
            raise RuntimeError(f"{arch} 第 {count+1} 题 {mode} 退出 {result.returncode}，要 {expected}，得 {got}")
        count += 1

    a, b = folder / "a.txt", folder / "b.txt"
    wide, other = folder / "中文😀.csv", folder / "no.bin"
    for file in (a, b, wide, other, c / "a.txt", c / "b.txt", outside / "a.txt"):
        file.write_bytes(b"original")
    cancel = ["ok=0 error=0 index=1 file=0 ext=0"]
    short = "ok=0 error=3003 index=1 file=0 ext=0"

    # ADR 0350 的打包约定。多选的末尾还有一个空串，A 版用 ASCII 样本，W 版含代理对。
    def legacy(mode, picks, packed, offset, ext, index=1):
        size = units(packed) + 1
        zeros = "".join(f" zero={units(packed[:i])}" for i, ch in enumerate(packed + "|") if ch == "|")
        ok = f"ok=1 error=0 index={index} file={offset} ext={ext}{zeros}"
        run(mode, picks, [packed], [ok], str(size))
        run(mode, picks, [], [f"{short} need={size}"], str(size - 1))

    # FNERR_BUFFERTOOSMALL。相同的 nMaxFile=1，只有 W 版放得下表示所需长度的 WORD。
    run("aopen", [a], [], [short], "1")
    run("wopen", [a], [], [short + " need=16"], "1")
    for variant in ("a", "w"):
        op, save = variant + "open", variant + "save"
        legacy(op, [a], r"C:\cases\a.txt|", 9, 11)
        legacy(op, [f"{b}\t{a}"], r"C:\cases|b.txt|a.txt|", 9, 0)
        legacy(op, [f"{c}/a.txt\t{c}/b.txt"], "C:\\|a.txt|b.txt|", 4, 0)
        legacy(save, [folder / "new"], r"C:\cases\new.txt", 9, 13)
        run(op, ["cancel"], [], cancel)
        run(save, [a], [], cancel)
        run(save, [f"+{a}"], [r"C:\cases\a.txt"], ["ok=1 error=0 index=1 file=9 ext=11 zero=14"])
        run(save, [a], [r"C:\cases\a.txt"], ["ok=1 error=0 index=1 file=9 ext=11 zero=14"], "15", "silent")
        run(op, [other], [], cancel)
        legacy(op, [f"2\t{other}"], r"C:\cases\no.bin|", 9, 12, 2)
    legacy("wopen", [wide], r"C:\cases\中文😀.csv|", 9, 14)
    legacy("wopen", [f"{wide}\t{b}"], r"C:\cases|中文😀.csv|b.txt|", 9, 0)
    legacy("wsave", [folder / "新😀"], r"C:\cases\新😀.txt", 9, 13)

    # OnFileOk 第一次否决，第二次换同长的名字。比较回调里的两次结果和 Show 返回后的最终结果。
    def item(name):
        return f"result=00000000 name=00000000 len={units(name)}"

    (folder / "资料").mkdir()
    for mode, first, second, one, two in [
        ("comopen", a, b, r"C:\cases\a.txt", r"C:\cases\b.txt"),
        ("comsave", folder / "one", folder / "two", r"C:\cases\one.txt", r"C:\cases\two.txt"),
        ("comfolder", folder, folder / "资料", r"C:\cases", r"C:\cases\资料"),
    ]:
        before = ["advise=00000000", f"OnFileOk=1 {item(one)}"]
        run(mode, [first, second], [one, two, two],
            [*before, f"OnFileOk=2 {item(two)}", f"show=00000000 {item(two)}"])
        run(mode, [first, "cancel"], [one], [*before, "show=800704c7 result=[89a-f][0-9a-f]{7}"])

    run("browse", [folder / "资料"], [r"C:\cases\资料"], ["pidl=1"])
    run("browse", ["cancel"], [], ["pidl=0"])
    # 0477。长名仍能用普通缓冲区传回。Shell 项达到 MAX_PATH 就要拒绝，不能把短名字交给回调。
    long_dir = c / ("d" * 128) / ("s" * 128)
    long_dir.mkdir(parents=True)
    just_fits = long_dir.with_name("s" * 127)
    just_fits.mkdir()
    run("browse", [just_fits], ["C:\\" + str(just_fits.relative_to(c)).replace("/", "\\")], ["pidl=1"])
    long_file = long_dir / "a.txt"
    long_file.touch()
    name = "C:\\" + str(long_file.relative_to(c)).replace("/", "\\")
    legacy("wopen", [long_file], name + "|", units(name) - 5, units(name) - 3)
    run("browse", [long_dir], [], ["pidl=0"])
    run("comopen", [long_file], [], ["advise=00000000", "show=800700ce result=[89a-f][0-9a-f]{7}"])

    if list(links.iterdir()) or a.read_bytes() != b"original" or set(folder.iterdir()) != {
        a, b, wide, other, folder / "资料"
    }:
        raise RuntimeError("面板改动了测试文稿、预建了文件或留下了额外的盘符")
    # ADR 0320、0350。选盘外文件只给所在目录，短缓冲保留映射，重选复用。
    run("wopen", [outside / "a.txt"], [], [short + " need=10"], "2")
    if (links / "y:").resolve() != outside:
        raise RuntimeError("短缓冲返回时未保留选择的目录")
    legacy("wopen", [outside / "a.txt"], r"Y:\a.txt|", 3, 5)
    if list(links.iterdir()) != [links / "y:"] or (links / "y:").resolve() != outside:
        raise RuntimeError("盘外文件的映射不对")
    print(f"{arch} 文件面板 {count} 项通过", flush=True)


for architecture in ("x86_64", "i686"):
    with tempfile.TemporaryDirectory(dir=target, prefix="panel-") as tmp:
        test(Path(tmp), architecture)
