# SPDX-License-Identifier: MIT
"""在仓库根运行 python3 -I tools/base-bench/replace.py。要两套 MinGW 和配套的 rt。"""
import argparse
import difflib
import json
import os
from pathlib import Path
from subprocess import check_output, run
import tempfile

ROOT = Path(__file__).resolve().parents[2]
TARGET = ROOT / "target-cx"
QUESTIONS = ROOT / "tools/nt-answers/two-files"
RT = ROOT / "rt"
ARCH = "x86_64-apple-darwin"


def build(folder):
    # 和 files-link.py 一样，取 Cargo 本次编出来的库。
    messages = check_output(["cargo", "build", "--locked", "--offline", "-j", "3", "--release",
                             "--target", ARCH, "-p", "base-host", "--message-format=json-render-diagnostics"],
                            cwd=ROOT / "base")
    out, = (Path(msg["out_dir"]) for msg in map(json.loads, messages.splitlines())
            if msg["reason"] == "build-script-executed" and "#base-host@" in msg["package_id"])
    release = TARGET / ARCH / "release"
    run(["cp", "-c", release / "keainie-base", release / "libbase_host.dylib", *out.glob("*.so"), folder], check=True)
    return folder / "keainie-base"


def check_answers(raw, cross):
    # Server 2025 原卷：标题、题名、顺序、错误码和文件内容都要对。跨进程在原位置多 40 道替换、8 道删除。
    rows = (QUESTIONS / "replace.windows-2025.txt").read_text().splitlines()
    local = [s for s in rows if "_far_" not in s.partition(" ")[0]]
    if (len(rows), len(local)) != (140, 92) or any(
        sum(s.startswith("RP/del_") for s in lines) != n for lines, n in [(rows, 24), (local, 16)]
    ):
        raise SystemExit("原卷题数变了，请重新核对同进程和跨进程范围")
    expected = rows if cross else local
    got = raw.decode("ascii").splitlines()
    # B141：只单列已知的这一种保留旧名的结果。真机答案也接受，其他变化仍算失败。
    known = "RP/del_other_name_no_delete 32 doc=old new=new other=old"
    index = expected.index("RP/del_other_name_no_delete 0 new=new other=old")
    different = got == expected[:index] + [known] + expected[index + 1:]
    if got != expected and not different:
        raise SystemExit("\n".join(difflib.unified_diff(expected, got, "真机", "底座", lineterm="")))
    replacements, deletions = (115, 24) if cross else (75, 16)
    score = f"ReplaceFile {replacements}/{replacements}，DeleteFile {deletions - different}/{deletions}"
    if cross:
        score += "，跨进程 48/48"
    if different:
        score += "，已知差异 " + known
    return score


def check_batch(raw):
    lines = raw.decode("ascii").splitlines()
    times = [line for line in lines if line.startswith("1\treplace\t1\t0\t10000\t")]
    if len(times) != 1 or not lines or lines[-1] != "END":
        raise SystemExit(f"万次替换没有完成 {lines[-5:]}")
    print(times[0], "END", sep="\n")


def test(base, arch, work, cross):
    print(arch, flush=True)
    home = work / "managed"
    disk = home / "base/drive_c"
    disk.mkdir(parents=True)
    links = disk.parent / "dosdevices"
    links.mkdir()
    (links / "c:").symlink_to("../drive_c")
    (work / "trash").mkdir()
    env = dict(os.environ, KEAINIE_HOME=str(home), KEAINIE_BASE_HOME=str(disk.parent),
               KEAINIE_BASE_TRASH_TEST=str(work / "trash"), HOME=str(work), TMPDIR=str(work))
    command = [base, "--ntdll-start", RT / "lib/wine/x86_64-windows/ntdll.dll"]
    compiler = [arch + "-w64-mingw32-gcc", "-O2", "-Wall", "-Wextra", "-Werror", "-static"]
    run([*compiler, QUESTIONS / "replace.c", "-o", disk / "replace.exe"], check=True)
    args = [] if cross else ["--local"]
    raw = check_output([*command, "replace.exe", *args], cwd=disk, env=env, timeout=55)
    print(check_answers(raw, cross))
    if cross:
        return
    run([*compiler, ROOT / "tools/base-bench/files.c", "-lntdll", "-o", disk / "files.exe"], check=True)
    check_batch(check_output([*command, "files.exe", "1", "small"], cwd=disk, env=env))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="默认只查同进程答案，再核对万次替换。")
    parser.add_argument("--cross", action="store_true", help="只对完整原卷，包含另起进程的 48 题")
    options = parser.parse_args()
    TARGET.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=TARGET) as tmp:
        os.environ.pop("KEAINIE_BASE_BATCH", None)
        os.environ.update(CARGO_TARGET_DIR=str(TARGET), CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0",
                          CARGO_PROFILE_TEST_DEBUG="0", TMPDIR=tmp, KEAINIE_BASE_RT=str(RT),
                          KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1", KEAINIE_BASE_LANG="en-US",
                          KEAINIE_BASE_PRINT_TEST="1", KEAINIE_BASE_OPEN_TEST="1")
        binary = build(Path(tmp))
        for bits in ("x86_64", "i686"):
            with tempfile.TemporaryDirectory(dir=tmp) as scratch:
                test(binary, bits, Path(scratch), options.cross)
