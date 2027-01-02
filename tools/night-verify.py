# SPDX-License-Identifier: MIT
"""夜报的无头复验。只运行下面登记的命令，报告里的 shell 片段不作输入。"""
from collections import Counter, deque
from concurrent.futures import ThreadPoolExecutor
from contextlib import redirect_stdout
from functools import partial
import gzip
import io
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target-cx"
RT = ROOT / "rt"
NT = RT / "lib/wine/x86_64-windows/ntdll.dll"
SRC = ROOT / "tools/nt-answers"
ARCH = "x86_64-apple-darwin"
BITS = ("x86_64", "i686")
PYTHON = (sys.executable, "-IB")
# 机器正忙时 NIGHT_PATIENCE=3 把各项和整组的时限一起放宽三倍
PATIENCE = float(os.environ.get("NIGHT_PATIENCE", "1"))
LIMIT = 240 * PATIENCE
# 只跑名字对得上的，竖线隔开几个，如 NIGHT_ONLY='MSI|menuedge'。补跑没轮上的用
ONLY = os.environ.get("NIGHT_ONLY", "")
STOP = threading.Event()

# 合树时未过的 62 个源文件。按需要的设备拆开。同一端口的两种位数串行。
CROSS = """
edit/nestedrandom winscard ansilayer anycpu chromium/appc chromium/htable chromium/toks
classes conwin events homes32/look32 postdrop shape taskdlg wparams chromium/closeport
afdrecv afunix afunixchild bindall connecting httpd net notconn refused urgent bits
chromium/job chromium/lineage chromium/pgone chromium/plife chromium/ptimes chromium/secname
chromium/secname5 chromium/xdraw chromium/xdup chromium/xgone chromium/xmsg chromium/xthread
context dupkey limit names narrow pipes q_handed_pipe q_lent_pipe service service_many threads
two-files/handed two/capture two/fore two/order
"""
# watched、replace、save、corners、regshare 在下面另验两种位数和顺序。
EXTRA = """
fclasses rename deleting linkroot two-files/random two-files/posix two-files/race swap
reglink wowreg wowmark hkcr chromium/pipemode conopen coninherit stdgui stdinherit
hidpi keydrag captionmore placement dailyplace msgall taskpaint ctlbytes lang langtype
layouts ncclip reshape updateclip gdipalpha wic wic2 farchild ansimap edit/caret
"""
GPU = "childview duplicate evrpresenter print2d texlimit warp wgl"
SERIAL = set("afdrecv afunix afunixchild bindall connecting httpd net notconn refused urgent winscard".split())


def require(ok, detail):
    if not ok:
        raise ValueError(detail)


def environment(work):
    # ADR 0320。父进程传来的家、台子、代理、额外盘符和测试开关都不能接用。
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("KEAINIE_", "SMALL_", "DYLD_", "WINE", "CARGO_PROFILE_"))
           and not k.lower().endswith("_proxy") and k not in (
               "BASH_ENV", "ENV", "CDPATH", "RUST_TEST_THREADS", "PYTHONOPTIMIZE", "PYTHONPATH",
               "MAKEFLAGS", "MAKEFILES", "FAKE_END", "FAKE_REST")}
    for part in ("user", "home", "trash", "tmp"):
        (work / part).mkdir()
    env.update(KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1", KEAINIE_BASE_LANG="en-US",
               KEAINIE_BASE_PRINT_TEST="1", KEAINIE_BASE_OPEN_TEST="1", KEAINIE_BASE_RT=str(RT),
               KEAINIE_BASE_TRASH_TEST=str(work / "trash"), KEAINIE_HOME=str(work / "home"),
               TMPDIR=str(work / "tmp"), KEAINIE_NIGHT_TMPDIR=str(work / "tmp"),
               CURL_HOME=str(work / "user"), NO_PROXY="*", no_proxy="*",
               CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0",
               CARGO_BUILD_JOBS="3", CARGO_TARGET_DIR=str(TARGET), CARGO_NET_OFFLINE="true",
               CLANG_MODULE_CACHE_PATH=str(work / "modules"), PYTHONDONTWRITEBYTECODE="1",
               RUST_TEST_THREADS="1", LC_ALL="en_US.UTF-8")
    return env


def last(path):
    with path.open("rb") as stream:
        stream.seek(max(0, path.stat().st_size - 4096))
        return " ".join(stream.read().decode(errors="replace").split())[-360:]


def diagnostics(out, err):
    # ShellCheck 的结尾是帮助链接，Rust 的结尾可能只有失败数。优先列文件行号或用例名。
    if out.stat().st_size <= 2 << 20:
        data = out.read_text(errors="replace")
        warnings = re.findall(r"^In (.+) line (\d+):$", data, re.M)
        if warnings:
            return "，".join(f"{file} 第 {','.join(n for f, n in warnings if f == file)} 行"
                             for file in sorted({f for f, _ in warnings}))
        failures = re.findall(r"^test (.*) \.\.\. FAILED$", data, re.M)
        if failures:
            return "，".join(failures)
        failed_lines = re.findall(r"^(?:FAIL |没过 |不对 ).*$", data, re.M)
        if failed_lines:
            return "，".join(failed_lines)
    return (last(out) + "  " + last(err)).strip()


class Case:
    def __init__(self, work, deadline):
        self.work, self.deadline = work, deadline
        self.env = environment(work)
        self.base = work.parent / "bin/keainie-base"
        self.home = work / "home"

    def view(self):
        # 旧题固定在 $PWD/target-cx 下写 exe、细账和家。只把输入和本次编译的文件接进来。
        for name in ("tools", "base", "rt", "wine"):
            (self.work / name).symlink_to(ROOT / name)
        target = self.work / "target-cx"
        target.mkdir()
        if self.base.is_file():
            debug = target / ARCH / "debug"
            out = debug / "build/base-host/current/out"
            out.mkdir(parents=True)
            for item in self.base.parent.iterdir():
                (debug / item.name).symlink_to(item)
                if item.suffix == ".so":
                    (out / item.name).symlink_to(item)
        self.env["CARGO_TARGET_DIR"] = str(target)
        return target

    def run(self, *cmd, cwd=None, seconds=55, cargo=False, **extra):
        start = time.monotonic()
        until = min(self.deadline, start + seconds * PATIENCE)
        require(not STOP.is_set() and start < until, "整组到时或已中断，未执行")
        env = self.env.copy()
        if not cargo:
            env["HOME"] = str(self.work / "user")
        env.update(extra)
        out, err = self.work / "stdout", self.work / "stderr"
        # 独立会话的组号就是启动时记下的 PID。只在超时或中断时收这次命令及其子进程。
        with out.open("wb") as stdout, err.open("wb") as stderr:
            proc = subprocess.Popen(cmd, cwd=cwd or self.work, env=env, stdin=subprocess.DEVNULL,
                                    stdout=stdout, stderr=stderr, start_new_session=True)
            while True:
                left = until - time.monotonic()
                if left <= 0 or STOP.is_set():
                    try:
                        os.killpg(proc.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    proc.wait(timeout=3)
                    raise ValueError("中断" if STOP.is_set() else f"超时 {time.monotonic()-start:.0f} 秒")
                try:
                    code = proc.wait(timeout=min(0.25, left))
                    break
                except subprocess.TimeoutExpired:
                    pass
        if code:
            raise ValueError(f"退出 {code}  {diagnostics(out, err)}")
        return out.read_bytes()

    def compile(self, arch, source, *libs, name="test.exe"):
        exe = self.work / name
        self.run(arch + "-w64-mingw32-gcc", "-O1", "-static", "-I", SRC, source, "-o", exe, *libs)
        return exe

    def pe(self, exe, *args, cwd=None):
        return self.run(self.base, "--ntdll-start", NT, exe, *args, cwd=cwd or self.home).replace(b"\r", b"")


def build(c):
    require(NT.is_file(), "缺 rt/lib/wine/x86_64-windows/ntdll.dll，需配套运行时")
    # Cargo 给出此次构建的 out_dir，不能按修改时间混进别的功能或架构的库。
    raw = c.run("cargo", "build", "--offline", "--locked", "-j", "3", "--target", ARCH, "-p", "base-host",
                "--message-format=json-render-diagnostics", cwd=ROOT / "base", cargo=True, seconds=135)
    folder, = (Path(row["out_dir"]) for row in map(json.loads, raw.splitlines())
               if row["reason"] == "build-script-executed" and "#base-host@" in row["package_id"])
    require((folder / "winemac.so").is_file(), "未生成 winemac.so")
    debug = TARGET / ARCH / "debug"
    c.base.parent.mkdir()
    for path in (debug / "keainie-base", debug / "libbase_host.dylib", *folder.glob("*.so")):
        shutil.copy2(path, c.base.parent / path.name)


def manifest(names):
    wanted = {name + ".c" for name in names}
    rows = [line.split("\t") for line in (SRC / "small.txt").read_text().splitlines()
            if line.partition("\t")[0] in wanted]
    missing = wanted - {r[0] for r in rows}
    require(not missing, f"small.txt 没有 {sorted(missing)}")
    return Counter((row[0], row[2]) for row in rows)


def grades(expected, data):
    left = expected.copy()
    errors = []
    for line in data.splitlines():
        row = line.split("\t")
        if len(row) != 3 or not left[row[0], row[-1]]:
            errors.append("多卷或格式不对 " + line[:80])
            continue
        source, score, floor = row
        left[source, floor] -= 1
        if not score.isascii() or not score.isdecimal() or int(score) < int(floor):
            errors.append(f"{source} {score}/{floor}")
    errors.extend(f"{s} 缺 {n} 份（底 {f}）" for (s, f), n in left.items() if n)
    require(expected and not errors, "，".join(errors) or "空卷")


def small(c, names, jobs):
    expected = manifest(names)
    dest = c.work / "scores"
    data = c.run("bash", SRC / "small.sh", c.base, RT, dest, *(name + ".c" for name in names),
                 SMALL_COUNT="1", SMALL_STRICT="1", SMALL_JOBS=str(jobs),
                 SMALL_SECONDS=str(int(75 * PATIENCE)), seconds=125, LC_ALL="C")
    grades(expected, data.decode())
    for log in dest.glob("*.err"):
        if "别的进程往这个进程放不了句柄" in log.read_text(errors="replace"):
            raise ValueError(f"{log.stem} 未开通进程间服务")
    # msgspeed 的底为 0。pipe-quota 要逐行对 6 行，别处多答对不能抵掉这里漏答。
    for name in ("pipes", "ctlbytes"):
        if name not in names:
            continue
        for suffix in ("", "-32"):
            got = (dest / f"{name}{suffix}.txt").read_bytes()
            if name == "ctlbytes":
                ref = SRC / ("ctlbytes32" if suffix else "ctlbytes") / "windows-2025.tsv"
                pattern = rb"^CtlBytes/MDIClient_.*$"
                want = re.findall(pattern, ref.read_bytes(), re.M)
                require(want and re.findall(pattern, got, re.M) == want, f"ctlbytes{suffix} MDIClient 有差异")
            else:
                ref = SRC / ("small32/pipes.windows-2025.txt" if suffix else "pipes/windows-2025.tsv")
                pattern = rb"^Pipes/(?:anon_(?:read|write)(?:_3)?|full_shape(?:_other)?)\s.*$"
                want = re.findall(pattern, ref.read_bytes(), re.M)
                require(len(want) == 6 and re.findall(pattern, got, re.M) == want, f"pipes{suffix} 配额 6 行不符")


def same(got, want, label):
    if got != want:
        a, b = got.splitlines(keepends=True), want.splitlines(keepends=True)
        i = next((j for j, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
        raise ValueError(f"{label} 第 {i+1} 行 得 {str(a[i:i+1])[:105]} 应 {str(b[i:i+1])[:105]}")


def command(*cmd, **options):
    def invoke(c):
        c.view()
        c.run(*(c.base if part == "BASE" else part for part in cmd), **options)
    return invoke


def reference(arch):
    return SRC / ("windows32" if arch == "i686" else "windows") / "windows-2025.tsv"


def registry(c, arch):
    # child-max、key-list：完整 67 行包含列举和查键的 18 行，只放行 32 位原有第 7 类差异。
    source, marker, _ = (SRC / "probe.c").read_text().partition("    if (missing) return 2;\n")
    require(marker, "probe.c 入口已变")
    probe = c.work / "key.c"
    probe.write_text(source + marker + "    q_registry(); return 0; }\n")
    got = c.pe(c.compile(arch, probe, "-ladvapi32"))
    want = re.search(rb"^NtOpenKey/missing.*?^NtSetValueKey/deleted_key[^\n]*\n", reference(arch).read_bytes(), re.M | re.S)
    require(want and len(want[0].splitlines()) == 67, "查键原卷不全")
    ref = want[0]
    if arch == "i686" and got != ref:
        ref = re.sub(rb"^(NtQueryKey/class_7\s.*)bytes=000400009999$", rb"\g<1>bytes=000000009999", ref, flags=re.M)
    same(got, ref, arch)
    out = c.pe(c.compile(arch, SRC / "regshare.c", "-municode", "-ladvapi32"))
    ref = SRC / ("small32/regshare.windows-2025.txt" if arch == "i686" else "regshare/windows-2025.tsv")
    require(len(out.splitlines()) == 48 and sorted(out.splitlines()) == sorted(ref.read_bytes().splitlines()),
            f"{arch} regshare 未对齐 48 行")


def disk(c):
    folder = c.home / "base/drive_c"
    folder.mkdir(parents=True)
    links = folder.parent / "dosdevices"
    links.mkdir()
    (links / "c:").symlink_to("../drive_c")
    return folder


def file_info(c, arch):
    # directory-sharing、folder-dispose、eof-space。Share 还须有另一进程的答复。
    folder = disk(c)
    exe = folder / "probe.exe"
    c.run("bash", SRC / "answers.sh", "build", exe, CC=arch + "-w64-mingw32-gcc")
    ref = reference(arch).read_bytes().splitlines()
    for groups, pattern, count in [
        ("NtQueryDirectoryFile", rb"NtQueryDirectoryFile/", 15),
        ("Eof Capacity", rb"NtSetInformationFile/(eof_|alloc_)|NtQueryVolumeInformationFile/cap", 48),
        ("Dispose", rb"NtSetInformationFile/dispose_", 18),
        ("ShareMore", rb"Nt(OpenFile/share_|CreateFile/share_(all_delete_on_close|no_delete_on_close|.*sync))", 20),
        ("Share", rb"Nt", 46),
    ]:
        rows = []
        for group in groups.split():
            lines = c.pe(exe, "only", group, cwd=folder).splitlines()
            require(lines and lines[-1] == b"END\tok", f"{group} 没答完")
            rows.extend(row for row in lines if re.match(pattern, row))
        if groups == "Share":
            start = next(i for i, row in enumerate(ref) if row.startswith(b"NtCreateFile/share_read_then_read\t"))
            end = next(i for i, row in enumerate(ref) if row.startswith(b"NtOpenFile/share_dir_sync_list\t"))
            want = ref[start:end + 1]
        else:
            want = [row for row in ref if re.match(pattern, row)]
        require(len(want) == count, f"{groups} 原卷 {len(want)} 行，应有 {count} 行")
        same(b"\n".join(rows), b"\n".join(want), groups)


def paired(c, test, name):
    # 同一题换位数也要换家，特别是监看和未删干净的旧稿。
    first = None
    for arch in BITS:
        with tempfile.TemporaryDirectory(dir=c.work) as work:
            child = Case(Path(work), c.deadline)
            child.base = c.base
            child.env["TMPDIR"] = c.env["TMPDIR"]
            got = test(child, arch, name)
            if first is not None:
                same(got, first, name + " 两种位数")
            first = got


def file_answer(c, arch, name):
    # 双位数共用一份真机答案，继承和搬名另有同进程、跨位数对照。
    folder = disk(c)
    src = SRC / "two-files"
    flags = {"save": ["-municode"], "keep-close": ["-lntdll"]}.get(name, [])
    exe = c.compile(arch, src / (name + ".c"), *flags, name=folder / (name + ".exe"))

    def run(*args):
        return c.pe(exe.name, *args, cwd=folder)

    raw = run()
    if name == "keep-close":
        require(raw.count(b"KC/") == 7 and raw.endswith(b"END\n"), "交接缺行")
        same(run("--inherit"), raw, arch + " 继承")
        return raw
    if name == "replace":
        # 复用 replace.py --cross 判卷器，不再编一套 release。
        import runpy
        check = runpy.run_path(str(ROOT / "tools/base-bench/replace.py"))["check_answers"]
        require("跨进程 48/48" in check(raw, True), "替换跨进程缺行")
        return
    want = (src / (name + ".windows-2025.txt")).read_bytes().replace(b"\r", b"")
    same(raw, want, arch + " " + name)
    if name == "save":
        same(run("--many"), b"".join(want.splitlines(keepends=True)[:4]), arch + " 1200 件")
        raw = run("--moved")
        require(b"SV/moved_early" in raw and b"SV/moved_named" in raw, "搬名缺行")
        return raw


def replace_local(c, arch, name):
    # replace.py 无参数还要查同进程的 92 行和一万件替换，不能拿 --cross 代替。
    import runpy
    folder = disk(c)
    exe = c.compile(arch, SRC / "two-files/replace.c", name=folder / "replace.exe")
    check = runpy.run_path(str(ROOT / "tools/base-bench/replace.py"))["check_answers"]
    check(c.pe(exe.name, "--local", cwd=folder), False)
    files = c.compile(arch, ROOT / "tools/base-bench/files.c", "-lntdll", name=folder / "files.exe")
    rows = c.pe(files.name, "1", "small", cwd=folder).splitlines()
    require(rows[-1:] == [b"END"] and sum(r.startswith(b"1\treplace\t1\t0\t10000\t") for r in rows) == 1,
            f"{arch} {name} 缺万件替换结果")


def prepare_seed(c):
    # ADR 0357、prepare-seed.md。只在本轮的运行时副本改共享种子，预留临时盘和另一路的空间。
    lib = RT / "lib"
    used = c.run("du", "-sk", TARGET, lib).splitlines()
    require(sum(int(row.split()[0]) for row in used) < 1600 * 1024,
            "target-cx 加上运行时副本将超过 1600 MiB，需在较小的验收树跑")
    require(not lib.is_symlink() and not NT.is_symlink(), "不能在链接的运行时里预备")
    c.run("cp", "-cRp", lib, c.work)
    nt = c.work / NT.relative_to(RT)
    require(nt.resolve().is_relative_to(c.work) and not nt.samefile(NT), "运行时副本未隔离")
    share = c.work / "share"
    share.mkdir()
    for part in ("wine", "icu"):
        (share / part).symlink_to(RT / "share" / part)
    shutil.copytree(c.base.parent, c.work / "bin")
    base = c.work / "bin/keainie-base"
    c.env.pop("KEAINIE_BASE_RT")
    seed = share / "keainie/registry.seed"

    def prepare():
        c.run(base, "--prepare", nt)
        require(seed.read_bytes()[:8] == b"KNREADY1" and not seed.with_suffix(".folders").exists(),
                "准备文件头或目录清单不符")

    def start(name, count):
        home = c.work / name
        pids = home / "pids"
        pids.mkdir(parents=True)
        first = c.work / "first"
        if home != first:
            for item in ("machine-guid", "computer-name"):
                shutil.copyfile(first / item, home / item)
        c.run(base, "--ntdll-start", nt, "cmd", "/c", "exit", KEAINIE_BASE_HOME=str(home),
              KEAINIE_BASE_TEST_PIDS=str(pids))
        got = sum(p.is_file() for p in pids.rglob("*"))
        require(got == count, f"{name} 启动 {got} 个，应为 {count} 个")
        private = "runtime-registry.seed"
        same((home / private).read_bytes(), (first / private).read_bytes(), name)

    prepare()
    start("first", 1)
    prepare()
    start("again", 1)
    seed.rename(c.work / "saved")
    seed.write_bytes((c.work / "saved").read_bytes()[:512])
    start("broken", 3)
    prepare()
    start("repaired", 1)
    c.run(base, "--pack-seed", nt)
    require((share / "keainie/firstopen.bin").read_bytes()[:8] == b"KNFIRST1", "拼包文件头不符")
    seed.rename(c.work / "second")
    start("packed", 1)


# 以下补题尚未收到完整真机卷。只按各自研究记录比较进程间关系、位数或退出码。
PROBES = {"dupview": "-ladvapi32", "keycreate": "-municode -ladvapi32", "controlset": "-ladvapi32",
          "imagedel": "-lntdll", "normalized": "", "two-files/watchlink": "", "menuedge": "-luser32"}


def additional(c, arch, name):
    raw = c.pe(c.compile(arch, SRC / (name + ".c"), *PROBES[name].split()))
    require(raw, f"{arch} {name} 空卷")
    if name == "dupview":
        def values(label):
            return dict(re.findall(b"^" + label + rb"\s+(\S+)\s+00000000\s+(\S+)$", raw, re.M))
        require(len(values(b"source")) == 9 and values(b"source") == values(b"copy"), "九种查键视图没有完整交接")
    if name == "keycreate":
        acl = re.findall(rb"^Create/(?:first|again|child)\t(D:P[^\n]*\([^\n]*)$", raw, re.M)
        require(len(acl) == 3 and len(set(acl)) == 1, "建键、重开和子进程权限不一致")
    if name == "imagedel":
        require(raw.count(b"ImageDel/") == 63, "映像删除少于或多于 63 行")
    if name == "controlset":
        require(len(raw.splitlines()) == 9 and raw.count(b"\nopen ") == 8, "编号键和别名缺行")
    if name == "two-files/watchlink":
        require(raw.count(b" end\n") == 4, "硬链接监看未完成四轮")
    if name == "normalized":
        require(raw.endswith(b"Norm/clean\t1\n"), "查名未收尾")
    if name in ("imagedel", "menuedge", "controlset"):
        return raw


def send(c, arch):
    c.view()
    exe = c.compile(arch, SRC / "leave-send.c", "-lws2_32")
    c.run(*PYTHON, SRC / "leave-send.py", c.base, NT, exe)


def aside(c):
    # reboot-aside。旧登记已丢，备份位置有链接和两次重名，不得改掉任何一件旧稿。
    wide, narrow = [c.compile(a, ROOT / "tools/milestones/install/restart.c", "-municode", "-ladvapi32",
                              "-luser32", name=a + ".exe") for a in BITS]
    c.pe(narrow, "stage")
    state = c.home / "base"
    files = state / "drive_c/捏捏重启"
    (state / "reboot.drives").rename(c.home / "saved")
    old = state / "reboot.old"
    target = c.home / "expected"
    target.write_text("\\??\\C:\\捏捏重启\\new.txt\n!\\??\\C:\\捏捏重启\\held.txt\n")
    old.symlink_to(target)
    (state / "reboot.broken").write_text("keep")
    (state / "reboot.todo").write_text("first")
    c.pe(wide, "mark", "首开")
    require(old.is_symlink() and (files / "held.txt").read_text() == "old" and
            (files / "new.txt").read_text() == "new", "原稿或链接被改")
    c.pe(wide, "stage")
    (state / "reboot.todo").write_text("second")
    c.pe(narrow, "mark", "再开")
    require((files / "held.txt").read_text() == "new" and not (files / "new.txt").exists()
            and not (state / "reboot.todo").exists(), "续装没有接手")
    same((state / "reboot.old.2").read_bytes(), target.read_bytes(), "重名留底")
    for suffix, wanted in zip(("", ".2", ".3"), ("keep", "first", "second")):
        require((state / ("reboot.broken" + suffix)).read_text() == wanted, "重名时误改旧稿")


def restart(c, arch, mode):
    # reboot-root、reboot-drives、reboot-drive-write、reboot-records。全用测试家里的普通目录。
    folder = disk(c)
    state = folder.parent
    table = state / "reboot.drives"
    exe = c.compile(arch, ROOT / "tools/milestones/install/restart.c", "-municode", f'-DEDITION="{arch}"',
                    "-ladvapi32", "-luser32", name=folder / "restart.exe")
    def probe(expected, *args):
        same(c.pe(exe, *args, cwd=folder).strip(), expected.encode(), str(args))
    drive = "Q" if mode in ("换根", "缺盘") else "C"
    shared = c.home / "共享 目录"
    original = c.home / "原处"
    link = state / "dosdevices/q:"
    reply = folder / "reply.txt"
    here = folder if drive == "C" else shared
    src, dst = here / "temp", here / "app"
    place = ("place", drive + ":\\temp", drive + ":\\app")
    if drive == "C":
        probe(arch, "which")
        src.write_text("原稿")
        if mode == "硬链接":
            reply.write_text("正文")
            os.link(reply, table)
            probe("0", *place)
            require(table.samefile(reply) and reply.read_text() == "正文", "误改原件")
            table.unlink()
        else:
            table.mkdir()
            probe("0", *place)
            table.rmdir()
    else:
        if mode == "换根":
            shared.mkdir()
            link.symlink_to(shared)
            src.write_text("原稿")
        probe("1", *place)
        if mode == "换根":
            require("+2" in table.read_text().splitlines(), "缺新版盘表")
            shared.rename(original)
        else:
            require("Q" in table.read_text().splitlines(), "缺盘没有登记")
        shared.mkdir()
        if mode == "缺盘":
            link.symlink_to(shared)
        src.write_text("新稿")
    probe(arch, "which")
    want = "原稿" if drive == "C" else "新稿"
    require(not dst.exists() and src.read_text() == want and not (state / "reboot.old").exists(), "误续装")
    probe("1", *place)
    require(re.search(rf"^{drive} [0-9]+:[0-9]+:-?[0-9]+ /", table.read_text(), re.M), "登记缺卷号")
    probe(arch, "which")
    require(not src.exists() and dst.read_text() == want and not table.exists(), "重新登记未生效")
    if mode == "换根":
        require((original / "temp").read_text() == "原稿" and not (original / "app").exists(), "改了旧目录")
    if mode == "硬链接":
        require(reply.read_text() == "正文", "改了原件")


def network(c, arch):
    # notconn：48 条观测中只有这 12 条有真机答案。
    raw = c.pe(c.compile(arch, SRC / "notconn/entry.c", "-lws2_32"))
    pattern = r"^答 NC/tcp_(?:fresh|nonblock|bound|listening)_(?:recv|recvfrom|fionread) .*$".encode()
    want = re.findall(pattern, (SRC / "notconn/windows-2025.tsv").read_bytes(), re.M)
    got = re.findall(pattern, raw, re.M)
    require(len(want) == 12 and raw.count("答 NC/".encode()) == 48 and sorted(want) == sorted(got),
            "notconn 的 48 行或其中 12 行不符")


def language(c):
    c.env.update(KEAINIE_BASE_LANG="fr-FR", KEAINIE_LANGUAGE="he")
    for name in ("langfmt", "xamlclass", "xamlvalues"):
        outputs = []
        for arch in BITS:
            exe = c.compile(arch, SRC / (name + ".c"), "-lruntimeobject", "-luuid")
            raw = c.pe(exe, *(["--edges"] if name == "xamlvalues" else []))
            outputs.append(raw)
            (c.work / arch).write_bytes(raw)
        same(*outputs, name)
        require(raw, name + " 空卷")
        if name == "langfmt":
            c.run(*PYTHON, ROOT / "base/tests/lang.py", *BITS)
        if name == "xamlclass":
            for item in (b"Duration", b"Color"):
                require(b"WinRT/" + item + b"Helper\t00000000 1" in raw, "XAML 类未接上")


def cursor(c):
    source = c.work / "cursor.c"
    source.write_text('#include <windows.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include "w_cursor.h"\n'
                      'int main(void){if(wcsstr(GetCommandLineW(),L"--cursor-child"))return cursor_child();'
                      'probe_cursor();return 0;}\n')
    out = c.pe(c.compile("x86_64", source, "-lgdi32", "-luser32"))
    # 别的进程关着光标时这边查不到关在哪（B263），那两行不比
    want = [row for row in (SRC / "window/windows-2025.tsv").read_bytes().splitlines()
            if row.startswith(b"Window/cursor_") and not row.startswith(b"Window/cursor_clip_child")]
    require(want and all(row in out.splitlines() for row in want) and b"Window/cursor_done\t1" in out,
            "光标的行或结束行不符")


def hangs(c, arch, destroy=True):
    # hangs.md：禁用和直接销毁分别测，子窗醒来时两条销毁消息都要收到。时间没有真机门槛。
    raw = c.pe(c.compile(arch, SRC / "hangs.c", "-luser32"), "--far", *(["--destroy"] if destroy else []))
    require(b"hung slow=1 live=0" in raw and b"awake child=0 destroy=3" in raw and
            re.search(rb"^destroy=1 ms=\d+ child=", raw, re.M) and raw.endswith(b"END\n"),
            "跨进程销毁不符 " + raw.decode(errors="replace")[-220:])
    if not destroy:
        require(re.search(rb"^enable ms=\d+ disabled=1$", raw, re.M), "没能禁用")


def answers(name):
    ref = SRC / name / "windows-2025.tsv"
    return ref if ref.exists() else ref.with_name(ref.name + ".gz")


def d2d(c, name, arch, floor):
    # d2d.sh、d2dfx.sh：原分数与样点分开核对。底为 None 的没有真机卷，只查设备和结束标记。
    folder = disk(c)
    libs = "-ld2d1 -ld3d11 -ldxguid -luuid -lole32 -ldwrite -ld3dcompiler -lwindowscodecs -lgdi32 -luser32"
    c.compile(arch, SRC / (name + ".c"), *libs.split(), name=folder / "probe.exe")
    got = c.pe(r"C:\probe.exe").decode().replace("答 ", "")
    require(got.splitlines()[-1:] == ["END"], "没有 END")
    if name not in ("d2daa", "d2ddash"):
        require({"device/hardware\t00000000", "device/context\t00000000"} <= set(got.splitlines()),
                "没有硬件 D2D 设备上下文")
    if floor is None:
        return
    ref = answers(name)
    out = c.work / (name + ".out")
    out.write_text(got)
    score = c.run(*PYTHON, SRC / "d2dscore.py", name, ref, out, "diff").split()
    require(len(score) == 2 and int(score[0]) >= floor, f"得 {score!r}，底 {floor}，{last(c.work/'diff')}")
    if name in SAMPLES:
        details = c.run(*PYTHON, "-c", "import sys;sys.path.insert(0,sys.argv[1]);"
                        "from d2dcheck import compare,Path;compare(Path('.'),sys.argv[2])", SRC, name).decode()
        samples = re.search(r"整组样点 (\d+)/(\d+)", details)
        gone = re.search(r"缺 (\d+)，", details)
        require(samples and gone and int(samples[1]) >= SAMPLES[name] and int(gone[1]) <= LOST.get(name, 0),
                f"样点 {samples and samples[0]}，底 {SAMPLES[name]}，{details[:160]}")


def restart_pair(c):
    # reboot-progress、reboot-ledger。两种位数争同一个进度本，各用自己的输出文件。
    programs = [c.compile(a, ROOT / "tools/milestones/install/restart.c", "-municode", "-ladvapi32", "-luser32",
                          name=a + ".exe") for a in BITS]
    state = c.home / "base"
    files = state / "drive_c/捏捏重启"
    c.pe(programs[0], "list", "2")
    saved = state / "reboot.new"
    saved.mkdir()
    (saved / "mine").write_text("keep")
    c.pe(programs[0])
    require((files / "0 app.exe").read_text() == "old" and (files / "0 新").read_text() == "new", "未留住两稿")
    saved.rename(c.home / "saved")
    answer = "不对的 0 个，单子空了".encode()
    for exe in programs:
        same(c.pe(exe, "check", "2").strip(), answer, "恢复")
    require((c.home / "saved/mine").read_text() == "keep" and not (state / "reboot.todo").exists(), "旧稿或进度本不符")
    c.pe(programs[1], "list", "20")
    def check(exe):
        with tempfile.TemporaryDirectory(dir=c.work) as tmp:
            child = Case(Path(tmp), c.deadline)
            raw = child.run(c.base, "--ntdll-start", NT, exe, "check", "20", KEAINIE_HOME=str(c.home),
                            TMPDIR=c.env["TMPDIR"], cwd=c.home)
            same(raw.strip(), answer, exe.stem)
    with ThreadPoolExecutor(max_workers=2) as pool:
        list(pool.map(check, programs))


def find_files(c, arch):
    # listing-words：程序自己逐件查文件名，另核对七种查法的七轮采样。
    rows = c.pe(c.compile(arch, ROOT / "tools/base-bench/find.c")).splitlines()
    require(len(rows) == 50 and rows[-1] == b"END", "列目录缺行")
    samples = Counter((name, count) for _, name, count, us in (row.split() for row in rows[:-1]) if float(us) >= 0)
    require(len(samples) == 7 and set(samples.values()) == {7}, "列目录轮数不符")


def shrink(c, arch, name):
    # blt-shrink.md。dump 是二进制位图，不能像文本卷一样删 0x0d。
    exe = c.compile(arch, ROOT / "tools/base-bench/dibscale.c", "-lgdi32")
    pixels = c.run(c.base, "--ntdll-start", NT, exe, "dump", cwd=c.home)
    require(len(pixels) == 345600, f"{name} {arch} 只收到 {len(pixels)} 字节")
    return pixels


def value_sizes(c, arch):
    # value-max.md 的 RegQueryInfoKeyW 和 q_regenum.h。值名报字符数，数据报字节数。
    probe = c.work / "sizes.c"
    probe.write_text(r"""
#include <windows.h>
#include <stdio.h>
static int sizes(HKEY key) {
    DWORD count, longest, bytes;
    if (RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL,
                         &count, &longest, &bytes, NULL, NULL)) return 1;
    printf("%lu %lu %lu\n", count, longest, bytes);
    return 0;
}
int main(void) {
    HKEY key;
    DWORD how;
    BYTE data[37] = {0};
    if (RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\SizeTest", 0, NULL, REG_OPTION_VOLATILE,
                        KEY_ALL_ACCESS, NULL, &key, &how) || how != REG_CREATED_NEW_KEY) return 1;
    for (int i = 0; i < 512; ++i) {
        WCHAR name[12];
        swprintf(name, 12, L"v%03d", i);
        if (RegSetValueExW(key, name, 0, REG_BINARY, data, 3)) return 2;
    }
    if (sizes(key) || RegSetValueExW(key, L"Longer", 0, REG_BINARY, data, 37) || sizes(key)) return 3;
    if (RegSetValueExW(key, L"longer", 0, REG_BINARY, data, 1) || sizes(key)) return 4;
    if (RegDeleteValueW(key, L"LONGER") || sizes(key)) return 5;
    return RegCloseKey(key) != ERROR_SUCCESS;
}
""")
    raw = c.pe(c.compile(arch, probe, "-ladvapi32", "-Wall", "-Werror"))
    same(raw, b"512 4 3\n513 6 37\n513 6 3\n512 4 3\n", arch + " 注册表最长值")


def regsize(c):
    c.view()
    out = c.run("bash", "tools/base-bench/regsize.sh", c.base.parent, seconds=110)
    require(out.splitlines().count(b"END") == 2, "注册表短缓冲没跑完两份")


def alpha(c):
    for mode in ("--pixels", "--clip"):
        outputs = [c.pe(c.compile(a, SRC / "gdipalpha.c", "-lgdiplus", "-lgdi32", "-luser32"), mode) for a in BITS]
        same(*outputs, mode)
        (c.work / mode).write_bytes(outputs[0])
    c.run(*PYTHON, SRC / "gdipalpha/check.py", "--pixels", "--clip")


def drawing(c, arch):
    # brush-clip、clip-select 的内存图。沿用 window.c 的题头，核对裁剪、路径和画刷。
    probe = c.work / "clip.c"
    probe.write_text("""#include <windows.h>
#include <stdio.h>
#include "w_memdc.h"
#include "w_region.h"
#include "w_dibdraw.h"
#include "w_path.h"
#include "w_locked.h"
int main(void) {
    void *bits = NULL;
    rg_dc = CreateCompatibleDC(NULL);
    rg_bitmap = dibdraw_make(RG_W, -RG_H, 32, NULL, NULL, &bits);
    if (!rg_dc || !rg_bitmap || !bits) return 1;
    rg_bits = bits;
    rg_old_bitmap = SelectObject(rg_dc, rg_bitmap);
    rg_draw();
    rg_clip();
    SelectObject(rg_dc, rg_old_bitmap);
    DeleteObject(rg_bitmap);
    DeleteDC(rg_dc);
    dibdraw_tiles();
    probe_path();
    probe_path_more();
    probe_path_left();
    probe_locked();
    return 0;
}
""")
    raw = c.pe(c.compile(arch, probe, "-lgdi32", "-luser32"))
    def select(data):
        rows = data.splitlines()
        a = [r for r in rows if re.match(rb"Window/(rgn_draw_|clip_exclude|dibdraw_tile_)", r)]
        region = re.search(rb"^Window/clip_fresh\t.*?^Window/clip_meta_more\t[^\n]+", data, re.S | re.M)
        require(region, "缺 clip_fresh 或 clip_meta_more")
        b = region[0].splitlines() + [r for r in rows if re.match(
            rb"Window/(path_clip|path_clip_line|path_clip_fresh|path_left_bad_mode|path_left_empty|lk_exclude)\t", r)]
        require(len(a) == 35 and len(b) == 54, f"画刷 {len(a)}/35 裁剪 {len(b)}/54")
        return b"\n".join(a + sorted(b))
    same(select(raw), select((SRC / "window/windows-2025.tsv").read_bytes()), arch + " 画刷与裁剪")


def input_rows(c, arch):
    # input-status 只向无头台子投递。
    src = c.work / "input.c"
    src.write_text('#include <windows.h>\n#include <stdio.h>\n#include "w_input.h"\nint main(void){probe_input();return 0;}')
    raw = c.pe(c.compile(arch, src, "-luser32", "-lgdi32"))
    def fields(data):
        return b"\n".join(r for r in data.splitlines() if r.startswith(b"Window/input_"))
    want = fields((SRC / "window/windows-2025.tsv").read_bytes())
    require(len(want.splitlines()) == 33, "键鼠卷应有 33 行")
    same(fields(raw), want, arch + " 键鼠")


def trash(c):
    # ADR 0344 批量卷只用回调替身和临时 bin。
    c.view()
    c.env.pop("KEAINIE_BASE_RT")
    c.run("make", "-j", "3", "-f", "base/tests/trash.mk", "batch", f"BASE={c.base}",
          f"NTDLL={NT}", f"SHELL32={RT}/lib/wine")


def panels(c):
    c.view()
    c.run("make", "-j", "3", "-f", "base/tests/panels.mk", "probe")
    c.run(*PYTHON, ROOT / "base/tests/panels-pe.py")


def leave(c, group):
    raw = c.run("bash", SRC / "leave-states.sh", c.base, NT, c.work / "leave", group, seconds=70)
    require("一共 2 格" in raw.decode(), "没有验完两格")


def stop_cli(c):
    # env-stop.md。只在临时管理目录登记这一个底座。题目拒绝退出后须让它自行写完。
    target = "aarch64-apple-darwin"
    c.run("cargo", "build", "--offline", "--locked", "-j", "3", "--target", target, "-p", "keainie",
          "--bin", "keainie", cwd=ROOT, cargo=True)
    cli = TARGET / target / "debug/keainie"
    runtime = c.home / "runtimes/own"
    runtime.mkdir(parents=True)
    shutil.copyfile(RT / "keainie-runtime.json", runtime / "keainie-runtime.json")
    (runtime / "lib").symlink_to(RT / "lib")
    shutil.copytree(c.base.parent, runtime / "bin")
    env = c.home / "envs/demo"
    prefix = env / "prefix"
    folder = prefix / "drive_c"
    folder.mkdir(parents=True)
    (prefix / "dosdevices").mkdir()
    (prefix / "dosdevices/c:").symlink_to("../drive_c")
    (env / "keainie.json").write_text(json.dumps(dict(name="demo", schema=1, runtime="keainie-base-0.1.0",
                                       graphics="auto", sync="auto", retina=False, advertise_avx=False)))
    c.compile("x86_64", SRC / "leave-state.c", "-lole32", name=folder / "state.exe")
    c.run("bash", "-ec", r'''
        KEAINIE_BASE_HOME="$4" "$1" --ntdll-start "$2" state.exe 'C:\saved.txt' show no psave:4 >log &
        child=$!
        trap 'wait "$child" || true' EXIT
        for ((i=0;i<$5;i++)); do  # 刚拷的库 macOS 要先查一遍，忙时几十秒
            if grep -q ready log; then break; fi
            sleep 0.1
        done
        grep -q ready log || { echo "等了 $5 下还没开起来" >&2; exit 1; }
        code=0
        "$3" env stop demo --json >first || code=$?
        test "$code" = 3 || { echo "第一次停答 $code：$(cat first)" >&2; exit 1; }
        wait "$child"
        trap - EXIT
        "$3" env stop demo --json >last
    ''', "env-stop", c.base, NT, cli, prefix, str(int(300 * PATIENCE)), cwd=folder)
    first = json.loads((folder / "first").read_bytes())
    require(first.get("state") == "still-open" and first.get("reason") == "refused", "第一次没有拒绝")
    require(json.loads((folder / "last").read_bytes()).get("state") == "stopped", "第二次没有停好")
    require((folder / "saved.txt").read_text().splitlines() == [f"line {i}" for i in range(40)] + ["DONE"],
            "存盘少行或次序不对")


def files_verify(c, arch):
    folder = disk(c)
    c.compile(arch, ROOT / "tools/base-bench/files.c", "-lntdll", name=folder / "files.exe")
    for n in ("1", "4", "8"):
        got = c.pe("files.exe", n, "verify", cwd=folder)
        same(got, f"{n}\tverify\t10000\nEND\n".encode(), arch + " " + n)


def web(c):
    # ADR 0351、0366。--real 自带 ABI 和替身。缺 SDK 时单报缺件，不能拿替身的结果充数。
    missing = [s for s in ("WebView2.idl", "WebView2.h") if not (ROOT / "cx-things" / s).is_file()]
    require(not missing, "缺 cx-things/ 下的 " + "、".join(missing) + "，未核 ABI、未跑真引擎")
    require(NT.is_file(), "缺配套 rt")
    c.env.pop("KEAINIE_BASE_RT")
    raw = c.run(*PYTHON, ROOT / "base/tests/webview.py", "--real", cwd=ROOT, cargo=True, seconds=210)
    require(raw.count(b"stage child snapshot green") == 2 and b"real 64" in raw and b"real 32" in raw,
            "真引擎缺 64 或 32 位截图")


def direct(*cmd, **opts):
    return lambda c: c.run(*cmd, cwd=ROOT, **opts)


def drag(c, name):
    # scripts/check-base.sh 的两个 Foundation 替身，不接触系统拖放板。
    exe = c.work / name
    c.run("clang", "-Wall", "-Werror", "-fobjc-arc", "-fblocks", "-framework", "Foundation",
          ROOT / "base/tests" / (name + ".m"), "-o", exe)
    c.run(exe)


def metal(c):
    # 同 check-base.sh，真显卡组缺设备（77）也要报错。
    dxil = ROOT / "base/d3d12/dxil"
    exe = c.work / "test_shaders"
    c.run("clang++", "-std=c++17", "-O1", "-Wall", "-Wextra", "-Werror", "-fobjc-arc", "-I", dxil,
          "-o", exe, dxil / "test_shaders.mm", dxil / "dxil.cpp", "-framework", "Metal", "-framework", "Foundation")
    c.run(exe, ROOT / "tools/d3d12-probe/answers/windows-2025.tsv")


def cross_jobs():
    # 一路批量小题，一路专项。并行数最多 2 + 1，同端口的题分开。
    batches = []
    pool = [n for n in (CROSS + EXTRA).split() if n not in SERIAL and n != "edit/nestedrandom"]
    for i in range(0, len(pool), 10):
        part = pool[i:i+10]
        batches.append(("小题 " + part[0] + " 等", partial(small, names=part, jobs=2)))
    batches.extend([("回环小题", partial(small, names=sorted(SERIAL - {"winscard"}), jobs=1)),
                    ("编辑框", partial(small, names=["edit/nestedrandom"], jobs=2)),
                    ("智能卡", partial(small, names=["winscard"], jobs=1))])
    jobs = [
        ("续装 RunOnce", command("bash", "base/tests/installs.sh", "--process")),
        ("服务与任务", command("bash", "base/tests/services.sh", "--process")),
        ("管道逐项", command("bash", SRC / "pipes.sh", "BASE", RT)),
        ("语言与 XAML", language), ("光标", cursor), ("选择面板", panels),
        ("续装并发与恢复", restart_pair), ("重名留底", aside), ("临时回收目录", trash),
        ("无头窗口", command(*PYTHON, "base/tests/hands.py", "BASE", RT, "answers", seconds=90)),
        ("模拟多屏", command(*PYTHON, "tools/dpi-probe/multi.py")),
        ("HTTP 回环和 TLS", command(*PYTHON, "base/tests/net-loop.py", "--loop", "--tls")),
    ]
    for name in ("replace", "save", "watched", "corners", "keep-close"):
        jobs.append((name, partial(paired, test=file_answer, name=name)))
    for arch in BITS:
        for title, fn in (("查键与 regshare", registry), ("共享、容量与删除", file_info),
                          ("列目录", find_files), ("文件校验", files_verify), ("键鼠", input_rows),
                          ("未连接套接字", network), ("失去响应", hangs), ("注册表最长值", value_sizes)):
            jobs.append((title + " " + arch, partial(fn, arch=arch)))
        jobs.append(("失去响应时禁用 " + arch, partial(hangs, arch=arch, destroy=False)))
        for mode in ("换根", "缺盘", "硬链接", "登记失败"):
            jobs.append(("续装 " + mode + " " + arch, partial(restart, arch=arch, mode=mode)))
    jobs.extend((group, partial(leave, group=group)) for group in ("存盘帮手", "父程序晚开窗先走"))
    # 整份串着跑要三四分钟，忙时必超。一组十来秒，各算一项
    jobs.extend(("MSI " + mode, command("bash", "base/tests/installs.sh", "--" + mode)) for mode in
                "quick keep dual conditions links rmfiles environment backup backup-content registry ini payload shortcuts target".split())
    jobs.append(("任务并发", command("bash", "base/tests/services.sh")))
    jobs.extend((name, partial(paired, test=additional, name=name)) for name in PROBES)
    jobs.append(("注册表短缓冲", regsize))
    jobs.append(("预备中断与重建", prepare_seed))
    jobs.append(("同进程与万件替换", partial(paired, test=replace_local, name="replace")))
    batches.extend(("发送中退出 " + arch, partial(send, arch=arch)) for arch in BITS)
    batches.append(("CLI 拒绝退出后存盘", stop_cli))
    return batches, jobs


D2D = {"d2dgeomdraw": 18, "d2daa": 1522, "d2ddash": 186, "d2ddraw": 1879, "d2dround2": 962,
       "d2dprops": 530, "d2dblur": 818, "d2drange": 2923, "d2dround3": 668, "d2dtune": 2754, "d2dtune2": 2665, "d2dtune3": 2539}


# 容差内的整组样点，真显卡上跑出来的数，只许升
SAMPLES = {"d2dgeomdraw": 2, "d2ddraw": 223, "d2dround2": 108}
# 高光阴影和 HDR 色调映射没做，整组缺着，见 docs/research/d2dfx-rest.md。只许降
LOST = {"d2dround2": 24}


def gpu_jobs():
    jobs = [(name + " " + arch, partial(d2d, name=name, arch=arch, floor=floor))
            for arch in BITS for name, floor in D2D.items()]
    jobs.extend([("画刷与裁剪 " + arch, partial(drawing, arch=arch)) for arch in BITS])
    jobs.append(("GDI+ 透明度", alpha))
    jobs.append(("缩图逐字节", partial(paired, test=shrink, name="dibscale")))
    return [
        [("显卡小题", partial(small, names=GPU.split(), jobs=2)),
         ("虚拟 PDF 和状态", command("bash", "base/tests/print-preview.sh", "BASE", RT, seconds=100)),
         ("动画两卷", command("bash", SRC / "uianim.sh", RT, "answers", "BASE", seconds=110)),
         ("WIC 边界", command("bash", SRC / "wicleft.sh", RT, "BASE", seconds=110)),
         ("Metal 着色器", metal)],
        jobs,
    ]


def web_jobs():
    more = command(*PYTHON, "base/tests/webview-more.py", "BASE", RT, "webview-set", "webview-disk", "webview-site", "webview-static", "webview-face", seconds=210)
    return [[("WebView2 --real", web), ("WebView2 设置、请求和静态加载器", more)],
            [("接口分档", direct(*PYTHON, "base/tests/webview-order.py")),
             ("网页消息", direct("node", "base/tests/webview-js.mjs")),
             ("网页保存", command("make", "-j", "3", "-f", ROOT / "base/tests/webview.mk",
                             "root=" + str(ROOT), "state"))]]


def rust_tests(c, tree, arch, board=False):
    # fixtree：不能直接跑 cargo test --all，mac_window 有自己的 main，会真的开窗。
    # 用 Cargo 清单找实际的测试程序，既不猜哈希也不执行旧目标。每个程序单独给 HOME。
    args = ["cargo", "test", "--locked", "--offline", "-j", "3", "--target", arch + "-apple-darwin",
            "--no-run", "--message-format=json-render-diagnostics"]
    args += ["-p", "base-host", "--features", "named-board", "--test", "named_board"] if board else [
        "--workspace", "--tests"]
    raw = c.run(*args, cwd=tree, cargo=True, seconds=140)
    cases = [(row["target"]["name"], Path(row["manifest_path"]).parent, row["executable"])
             for row in map(json.loads, raw.splitlines()) if row["reason"] == "compiler-artifact"
             and row["profile"]["test"] and row["executable"] and row["target"]["name"] != "mac_window"]
    require(cases, "没有测试程序")
    failed = []
    for name, cwd, exe in cases:
        try:
            with tempfile.TemporaryDirectory(dir=c.work) as tmp:
                child = Case(Path(tmp), c.deadline)
                opts = [] if name in ("named_board", "main_thread") else [
                    "--test-threads=1", "--skip", "one_of_many_goes_on_with_what_was_left", "--skip", "mounts_a_real_image"]
                child.env["TMPDIR"] = c.env["TMPDIR"]
                if board:
                    child.env["KEAINIE_BASE_PASTEBOARD"] = "night-" + Path(tmp).name
                child.run(exe, *opts, cwd=cwd, seconds=90)
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            failed.append(f"{name} {error}")
        if STOP.is_set() or time.monotonic() >= c.deadline:
            failed.append("整组到时或中断，余项未验")
            break
    require(not failed, "\n".join(failed))


def registry_tests(c, arch):
    # reboot-records 和 ledger-tree-check 特别点名的忽略项。通知题要求事先不存在的目录。
    require(NT.is_file(), "缺 rt 的 ntdll.dll")
    raw = c.run("cargo", "test", "--locked", "--offline", "-j", "3", "--target", arch + "-apple-darwin",
                "-p", "base-host", "--lib", "--no-run", "--message-format=json-render-diagnostics",
                cwd=ROOT / "base", cargo=True, seconds=120)
    exe, = (row["executable"] for row in map(json.loads, raw.splitlines())
            if row["reason"] == "compiler-artifact" and row["profile"]["test"] and row["executable"])
    for name in ("failed_drive_record_does_not_notify", "runtime_registry::"):
        out = c.run(exe, "--ignored", "--test-threads=1", name, cwd=ROOT / "base/crates/host",
                    KEAINIE_BASE_HOME=str(c.home / name.rstrip(":")), KEAINIE_BASE_NTDLL=str(NT))
        require(re.search(rb"test result: ok\. [1-9]\d* passed", out), f"缺 {name} 测试")


def check_jobs():
    heavy, light = [], []
    for tree in (ROOT, ROOT / "base"):
        label = "底座" if tree != ROOT else "主树"
        heavy.append((label + "格式", lambda c, t=tree: c.run("cargo", "fmt", "--all", "--check", cwd=t, cargo=True)))
        for arch in ("aarch64", "x86_64"):
            heavy.append((label + " clippy " + arch, lambda c, t=tree, a=arch: c.run(
                "cargo", "clippy", "--offline", "--locked", "-j", "3", "--all-targets", "--target",
                a + "-apple-darwin", "--", "-D", "warnings", cwd=t, cargo=True, seconds=120)))
            heavy.append((label + " 测试 " + arch, partial(rust_tests, tree=tree, arch=arch)))
        heavy.append((label + " 依赖审查", lambda c, t=tree: c.run(
            "cargo", "deny", "--offline", "--locked", "check", cwd=t, cargo=True)))
    for arch in ("aarch64", "x86_64"):
        heavy.append(("登记与通知 " + arch, partial(registry_tests, arch=arch)))
        heavy.append(("独立命名板 " + arch, partial(rust_tests, tree=ROOT / "base", arch=arch, board=True)))
    heavy.append(("Swift", direct("bash", "scripts/test-swift.sh", seconds=90, KEAINIE_SWIFT_JOBS="3")))
    light.append(("全库脚本和 ADR", direct("bash", "scripts/check.sh", "--static", LC_ALL="C")))
    for name in ("drag-receipt", "drag-formats"):
        light.append((name, partial(drag, name=name)))
    for script in ("scripts/bench.sh", "tools/nt-traffic/traffic.sh", "tools/nt-answers/answers.sh",
                   "tools/base-round/test.sh", "tools/shader-corpus/test.sh",
                   "scripts/test-install.sh", "scripts/test-install-app.sh",
                   "scripts/test-package-app.sh"):
        flags = ["--self-test"] if "test" not in Path(script).name else []
        light.append((script, direct("bash", script, *flags, LC_ALL="C")))
    for cmd in (("actionlint",), ("shellcheck", "-S", "warning", "tools/night-verify.sh", "tools/nt-answers/small.sh"),
                (*PYTHON, "tools/locale-move/left.py", "--check"), (*PYTHON, "tools/base-bench/test_replace.py"),
                (sys.executable, "-B", "tools/nt-answers/askpack/test_pack.py"), ("bash", "tools/night-verify.sh", "--self-test")):
        light.append((" ".join(cmd[2:] if cmd[:2] == PYTHON else cmd), direct(*cmd)))
    return heavy, light


def batch(folder, deadline, lanes, share=False):
    # 只允许小题这路跑完后接手专项，不能反过来并排跑两批小题或两次 Cargo。
    queues = [deque(lane) for lane in lanes]

    def pending(lane):
        for queue in queues[lane:] if share else [queues[lane]]:
            while True:
                try:
                    job = queue.popleft()
                except IndexError:
                    break
                yield job

    def run_lane(lane):
        # peer::socket_path 在深目录会改用 TMPDIR。给本轮留短路径，避免超过 103 字节。
        failed = 0
        for i, (label, fn) in enumerate(pending(lane)):
            try:
                require(not STOP.is_set() and time.monotonic() < deadline, "整组到时或中断，未运行")
                work = folder / f"{lane}-{i}"
                work.mkdir()
                try:
                    fn(Case(work, deadline))
                finally:
                    shutil.rmtree(work)
            except (Exception, SystemExit) as error:
                failed += 1
                print(f"未过 {label}  {error}", flush=True)
        return failed
    with ThreadPoolExecutor(max_workers=len(lanes)) as pool:
        return sum(pool.map(run_lane, range(len(lanes))))


def verify(group, folder):
    deadline = time.monotonic() + LIMIT
    lanes = {"cross": cross_jobs, "gpu": gpu_jobs, "web": web_jobs, "check": check_jobs}[group]()
    if ONLY:
        lanes = [[job for job in lane if re.search(ONLY, job[0])] for lane in lanes]
        require(any(lanes), "没有名字对得上的项")
    total = sum(map(len, lanes))
    if group != "check":
        if batch(folder, deadline, [[("编译或运行时", build)]]):
            print(f"{group} 共 {total} 项，准备失败，均未运行")
            return 1
    failed = batch(folder, deadline, lanes, share=group in ("cross", "gpu"))
    print(f"{group} 共 {total} 项，过 {total-failed}，未过 {failed}")
    return int(failed != 0 or STOP.is_set())


def self_test(folder):
    # 无须运行时或图形设备。
    sources = (CROSS + EXTRA + GPU).split()
    require(len(sources) == len(set(sources)), "重复选题")
    rows = manifest(sources)
    batches = [fn.keywords["names"] for lane in (*cross_jobs(), *gpu_jobs()) for _, fn in lane
               if isinstance(fn, partial) and fn.func is small]
    require(Counter(s for batch in batches for s in batch) == Counter(sources), "小题调度漏选或重选")
    require(all(floor != "0" for _, floor in rows), "零分题须另写判据")
    files = {s + ".c" for s in sources}
    for line in (SRC / "small.txt").read_text().splitlines():
        row = line.split("\t")
        if row[0] in files:
            for path in row[:2]:
                require((SRC / path).is_file(), "缺 " + path)
    for name, floor in D2D.items():
        require((SRC / f"{name}.c").is_file(), "缺 " + name)
        if floor:
            ref = answers(name)
            data = gzip.decompress(ref.read_bytes()) if ref.suffix == ".gz" else ref.read_bytes()
            require(len(data.splitlines()) >= floor, name + " 缺答卷")
    example = "regshare.c\t48\t48\n"
    expected = manifest(["regshare"])
    grades(expected, example * 2)
    for wrong in ("", example, example * 3, example.replace("48", "2", 1) + example,
                  example.replace("48", "0") * 2, example + "unknown", *(
                      example + f"regshare.c\t{score}\t48" for score in ["收尾失败", "编不过", "运行失败", "-1", "48x"])):
        try:
            grades(expected, wrong)
        except ValueError:
            continue
        raise ValueError("误收 " + wrong)
    def sample(c):
        require(c.env["KEAINIE_HOME"] != c.env["KEAINIE_BASE_TRASH_TEST"] and
                "KEAINIE_BASE_HOME" not in c.env and "HTTP_PROXY" not in c.env, "未隔离")
        c.view()
        require(c.run("bash", "-c", 'test "$KEAINIE_BASE_HEADLESS$KEAINIE_BASE_ONE_DISPLAY$KEAINIE_BASE_PRINT_TEST$KEAINIE_BASE_OPEN_TEST" = 1111 && echo ok') == b"ok\n", "缺隔离变量")
        try:
            c.run("bash", "-c", "exit 7")
        except ValueError as error:
            require("退出 7" in str(error), str(error))
        else:
            raise ValueError("错误退出被掩盖")
    require(not batch(folder, time.monotonic() + 10, [[("隔离", sample)], [("并行", sample)]]), "并行自测失败")
    seen, failures = [], io.StringIO()
    def fail(c):
        (c.home / "残留").touch()
        raise ValueError("预期失败")
    jobs = [("失败", fail)] + [(str(i), lambda c, n=i: seen.append(n)) for i in range(12)]
    with redirect_stdout(failures):
        require(batch(folder, time.monotonic() + 10, [[], jobs], share=True) == 1, "错算失败")
        require(batch(folder, time.monotonic() - 1, [jobs]) == len(jobs), "到时仍起题")
    require(sorted(seen) == list(range(12)) and len(failures.getvalue().splitlines()) == 14, "并行漏题或误报")
    require(not any(folder.iterdir()), "自测家没清掉")
    # 让真正的 small.sh 跑一份替身。即使输出全对，退出异常也必须判失败。
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        c = Case(Path(tmp), time.monotonic() + 15)
        fake = c.work / "fake"
        fake.write_text("""#!/bin/bash
case "$*" in
  *handed.exe) cat "$ANSWERS"; exit "$RESULT" ;;
esac
exit 0
""")
        fake.chmod(0o700)
        for arch in BITS:
            (c.work / (arch + "-w64-mingw32-gcc")).symlink_to(fake)
        for rc in ("0", "1"):
            raw = c.run("bash", SRC / "small.sh", fake, c.work, c.work / rc, "two-files/handed.c",
                        PATH=str(c.work) + os.pathsep + c.env["PATH"], SMALL_COUNT="1", SMALL_JOBS="1",
                        SMALL_STRICT="1", ANSWERS=str(SRC / "two-files/handed.windows-2025.txt"), RESULT=rc)
            score = "9" if rc == "0" else "运行失败"
            same(raw, f"two-files/handed.c\t{score}\t9\n".encode(), "小题退出码")
    print(f"自测通过，{len(sources)} 份源文件，小题清单 {sum(rows.values())} 组，拒收 11 份错卷")


def main():
    groups = {"跨进程": "cross", "真显卡": "gpu", "网页真引擎": "web", "整套检查": "check"}
    arg = sys.argv[1] if len(sys.argv) == 2 else ""
    group = groups.get(arg, arg)
    if group not in (*groups.values(), "--self-test"):
        print("用法 tools/night-verify.sh cross|gpu|web|check|--self-test", file=sys.stderr)
        return 2
    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, lambda *_: STOP.set())
    TARGET.mkdir(exist_ok=True)
    require(not TARGET.is_symlink(), "target-cx 不应指向别处")
    with tempfile.TemporaryDirectory(dir=TARGET, prefix="n") as tmp:
        if group == "--self-test":
            self_test(Path(tmp))
            return 0
        return verify(group, Path(tmp))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print("未过 验收入口", error, file=sys.stderr)
        sys.exit(1)
