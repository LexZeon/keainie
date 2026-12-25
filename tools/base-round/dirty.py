#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 查底座有没有多看参数没用到的高位。x64 上比 8 个字节短的参数（ULONG、BOOL、BOOLEAN、枚举）高位没定（文档「x64 calling convention」的
# Parameter passing），程序里碰巧多半是 0，看了也不出事；栈上的是旧东西时才错，时有时无。先前 NtUserBuildHwndList 的「有几格」
# 照 64 位比，窗口一多就写坏程序的堆。
#
#   python3 tools/base-round/dirty.py                             只扫代码（1 秒）：每个系统调用的处理函数，窄的参数有没有当场照宽窄取
#   python3 tools/base-round/dirty.py <运行时文件夹> <工作文件夹> [带 dirty 编好的底座程序]
#       扫完再跑：64 位的整卷和窗口题，高位都是垃圾的、都清干净的（KEAINIE_BASE_DIRTY=0）同时各跑一遍，清干净时对、弄脏就不对的
#       再跑一遍还这样的才算。三分来钟（窗口题里等着的多，机器闲着也差不多；要再跑的多三分钟）。没给底座程序就自己编（一分钟），
#       放在工作文件夹里。
#       加 --small 把小题（small.sh）也这样跑，多四分钟。
# 有毛病退出 1。要 Rosetta、mingw-w64。参数的宽窄在 base/crates/host/src/widths.tsv（widths.py 生成）。
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HOST = ROOT / "base/crates/host/src"
ANSWERS = ROOT / "tools/nt-answers"
# 第几个参数是算出来的，取的都是指针、句柄（真有 8 个字节）的函数
WIDE_ONLY = {"change_memory", "map_view", "map_view_ex", "flush_memory", "get_layered", "update_layered", "access_check", "compare_tokens"}
CASTS = {"u8": 1, "i8": 1, "u16": 2, "i16": 2, "u32": 4, "i32": 4}
METHODS = {"u32": 4, "boolean": 1, "handle": 8, "get": 8}


def widths():
    lines = (HOST / "widths.tsv").read_text().splitlines()
    return dict(line.split("\t") for line in lines if not line.startswith("#"))


def closing(text, at):
    """`at` 起头一个括号配对的那个后面"""
    pairs = {"(": ")", "{": "}"}
    opened, depth = text[at], 0
    for i in range(at, len(text)):
        depth += (text[i] == opened) - (text[i] == pairs[opened])
        if not depth:
            return i + 1
    raise ValueError("括号不配对")


def functions():
    """收 `&Arguments` 的函数：名字 → [(文件, 函数体从第几行起, 参数叫什么, 函数体)]"""
    found = {}
    for path in HOST.rglob("*.rs"):
        text = path.read_text().split("#[cfg(test)]\nmod tests")[0]
        text = re.sub(r"//[^\n]*", lambda m: " " * len(m[0]), text)
        for m in re.finditer(r"\bfn (\w+)(?:<[^({]*>)?\(", text):
            end = closing(text, m.end() - 1)
            name = re.search(r"(\w+)\s*:\s*&Arguments\b", text[m.end() : end])
            if name:
                start = text.index("{", end)
                body = text[start : closing(text, start)]
                found.setdefault(m[1], []).append((path.relative_to(ROOT), text.count("\n", 0, start) + 1, name[1], body))
    return found


def handlers(found):
    """系统调用的名字 → 处理函数。直接写在表里的闭包也放进 `found`"""
    path = HOST / "calls.rs"
    text = path.read_text()
    start = text.index("{", text.index("pub fn named(name"))
    end = closing(text, start)
    chosen = {}
    arms = list(re.finditer(r'((?:"\w+"\s*\|?\s*)+)=>\s*', text[start:end]))
    for arm, after in zip(arms, arms[1:] + [None]):
        names = re.findall(r'"(\w+)"', arm[1])
        body = text[start + arm.end() : start + after.start() if after else end]
        target = re.match(r"Self::(\w+)", body)
        closure = re.search(r"\|\s*\w+\s*,\s*(\w+)\s*\|", body)
        if target:
            target = target[1]
        else:
            target = "表里的 " + names[0]
            line = text.count("\n", 0, start + arm.end()) + 1
            found[target] = [(path.relative_to(ROOT), line, closure[1] if closure else "a", body)]
        chosen.update(dict.fromkeys(names, target))
    return chosen


def scan():
    table, found = widths(), functions()
    bad, looked, unlisted = {}, set(), []

    def follow(call, function, seen):
        if function in seen:
            return
        seen.add(function)
        for path, first, a, body in found[function]:
            for m in re.finditer(rf"\b{a}\s*\.(u32|boolean|handle|get)\(([^()]*)\)(?=(\s*(?:as (\w+)|& 0xffff_ffff))?)", body):
                line = first + body.count("\n", 0, m.start())
                looked.add((path, line, m.start()))
                read = min(METHODS[m[1]], CASTS.get(m[4], 4 if m[3] and "&" in m[3] else 8))
                source = body.split("\n")[line - first].strip()
                if not m[2].strip().isdigit():
                    if read == 8 and function not in WIDE_ONLY:
                        bad[path, line, m[0]] = f"{call} 取的是第几个要算，没说多宽：{source}"
                    continue
                which = int(m[2])
                if which >= len(table[call]):
                    bad[path, line, which] = f"{call} 没有第 {which} 个参数（从 0 数）：{source}"
                # 替别的进程跑的，那边把桌面的号放在这一格（host/src/calls/find.rs）
                elif read > int(table[call][which]) and "is_for_another()" not in source:
                    bad[path, line, which] = f"{call} 的第 {which} 个参数只有 {table[call][which]} 个字节，读了 {read} 个：{source}"
            # 整套参数交给下一个函数的，接着看那一个
            for m in re.finditer(r"(?:self|Self|calls)(?:\.|::)(\w+)\(", body):
                given = body[m.end() : closing(body, m.end() - 1) - 1]
                if m[1] in found and re.search(rf"(?:^|[\s,(&]){a}\s*(?:,|$)", given.strip()):
                    follow(call, m[1], seen)

    for call, function in handlers(found).items():
        if call not in table or function not in found:
            unlisted.append(call)
        else:
            follow(call, function, set())
    for (path, line, _), what in sorted(bad.items(), key=lambda one: (str(one[0][0]), one[0][1])):
        print(f"{path}:{line} {what}")
    if unlisted:
        print("表里没有、或者找不到处理函数的：", *unlisted)
    print(f"扫代码：取参数的 {len(looked)} 处，{len(bad) + len(unlisted)} 处不对", flush=True)
    return not bad and not unlisted


def answers(path):
    """题 → 答案；收 `path`（文件，或者一个个文件）里头一次答的"""
    found = {}
    for line in path.read_text(errors="replace").splitlines():
        name, tab, answer = line.partition("\t")
        if tab:
            found.setdefault(name, answer)
    return found


def build(work):
    target = os.environ.get("CARGO_TARGET_DIR", str(work / "target"))
    command = ["cargo", "build", "-q", "--release", "--target", "x86_64-apple-darwin", "-p", "base-host", "--features", "dirty"]
    subprocess.run(command, cwd=ROOT / "base", env={**os.environ, "CARGO_TARGET_DIR": target}, check=True)
    (work / "bin").mkdir(exist_ok=True)
    for name in ["keainie-base", "libbase_host.dylib"]:
        shutil.copy2(Path(target) / "x86_64-apple-darwin/release" / name, work / "bin" / name)
    return work / "bin/keainie-base"


class Runs:
    def __init__(self, base, runtime, work):
        self.base, self.runtime, self.work = base, runtime, work
        self.true = {
            "whole": [answers(p) for p in (ANSWERS / "windows").glob("*.tsv")],
            "window": [answers(p) for p in (ANSWERS / "window").glob("windows-*.tsv")],
        }

    def start(self, part, rubbish, name):
        exe, *arguments = part
        folder = self.work / f"run-{name}"
        shutil.rmtree(folder, ignore_errors=True)
        (folder / "home").mkdir(parents=True)
        ntdll = self.runtime / "lib/wine/x86_64-windows/ntdll.dll"
        ours = {"RT": self.runtime, "LANG": "en-US", "HEADLESS": "1", "ONE_DISPLAY": "1", "DIRTY": rubbish}
        environment = {**os.environ, "KEAINIE_HOME": str(folder / "home")}
        environment.update({f"KEAINIE_BASE_{key}": str(value) for key, value in ours.items()})
        command = ["timeout", "300", self.base, "--ntdll-start", ntdll, self.work / f"{exe}.exe", *arguments]
        with open(folder / "out", "wb") as out, open(folder / "err", "wb") as err:
            return folder, subprocess.Popen(command, cwd=folder, env=environment, stdin=subprocess.DEVNULL, stdout=out, stderr=err)

    def both(self, parts):
        """每份弄脏、清干净各跑一遍：清干净时对、弄脏就不对的题（没答的也算），和退出码不一样的"""
        started = {
            (part, how): self.start(part, rubbish, f"{'-'.join(part)}-{how}")
            for part in parts
            for how, rubbish in [("dirty", "DEADBEEFDEADBEEF"), ("clean", "0")]
        }
        done = {}
        for key, (folder, running) in started.items():
            code = running.wait()
            done[key] = (answers(folder / "out"), code)
            shutil.rmtree(folder / "home", ignore_errors=True)
        worse, right = {}, 0
        for part in parts:
            (dirty, dirty_code), (clean, clean_code) = done[part, "dirty"], done[part, "clean"]
            for question, answer in clean.items():
                if any(true.get(question) == answer for true in self.true[part[0]]):
                    right += 1
                    if not any(true.get(question) == dirty.get(question) for true in self.true[part[0]]):
                        worse[part, question] = (answer, dirty.get(question, "（没答）"))
            if dirty_code != clean_code:
                worse[part, "退出码"] = (clean_code, dirty_code)
        return worse, right


def run(base, runtime, work):
    for exe, how in [("whole", "build"), ("window", "build-window")]:
        subprocess.run(["bash", ANSWERS / "answers.sh", how, work / f"{exe}.exe"], check=True, capture_output=True)
    runs = Runs(base, runtime, work)
    parts = [("whole",), ("window", "first"), ("window", "rest"), ("window", "last")]
    worse, right = runs.both(parts)
    print(f"整卷和窗口题：清干净时对的 {right} 道，弄脏就不对的 {len(worse)} 道", flush=True)
    if not worse:
        return True
    # 有几道跟着机器忙不忙一会儿对一会儿错：再跑一遍，两遍都这样的才算
    again, _ = runs.both(sorted({part for part, _ in worse}))
    left = [key for key in worse if key in again]
    for part, question in left:
        clean, dirty = again[part, question]
        print(f"  {question}\n    清干净 {str(clean)[:200]}\n    弄脏　 {str(dirty)[:200]}")
    print(f"再跑一遍还这样的 {len(left)} 道")
    return not left


def small(base, runtime, work):
    scores = []
    for rubbish in ["DEADBEEFDEADBEEF", "0"]:
        folder = work / f"small-{rubbish}"
        environment = {**os.environ, "KEAINIE_BASE_DIRTY": rubbish, "SMALL_COUNT": "1"}
        done = subprocess.run(["bash", ANSWERS / "small.sh", base, runtime, folder], env=environment, capture_output=True, text=True)
        rows = [line.split("\t") for line in done.stdout.splitlines()]
        scores.append([(row[0], row[2], int(row[1]) if row[1].isdigit() else -1) for row in rows if len(row) == 3])
        shutil.rmtree(folder, ignore_errors=True)
    worse = [(name, dirty, clean) for (name, _, dirty), (_, _, clean) in zip(*scores) if dirty < clean]
    for name, dirty, clean in worse:
        print(f"  {name} 清干净对 {clean} 行，弄脏对 {dirty} 行")
    print(f"小题 {len(scores[0])} 份，弄脏就少对的 {len(worse)} 份（差一两行的先单独多跑几遍）")
    return not worse and scores[0] and len(scores[0]) == len(scores[1])


def main():
    given = [one for one in sys.argv[1:] if one != "--small"]
    fine = scan()
    if given:
        runtime, work = Path(given[0]).resolve(), Path(given[1]).resolve()
        work.mkdir(parents=True, exist_ok=True)
        base = Path(given[2]).resolve() if len(given) > 2 else build(work)
        fine &= run(base, runtime, work)
        if "--small" in sys.argv:
            fine &= bool(small(base, runtime, work))
    sys.exit(0 if fine else 1)


main()
