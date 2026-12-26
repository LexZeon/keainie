#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""几个软件一起在底座上跑，汇总它们撞上的「底座还没做」，按类排先后（ADR 0311：按类成批做）。

用法：python3 -I tools/base-round/missing.py <keainie-base> <ntdll.dll> <清单.tsv> [日志文件夹]

清单每行：名字<TAB>工作文件夹<TAB>最多跑几秒<TAB>程序和参数（空格分开，参数里不能有空格）。# 开头的是注释。
每个软件跑到自己退出或超时（图形界面的程序一般是超时，说明进了消息循环）。底座打的「底座还没做…」逐行收起来：
没做的系统调用、没做的子号、没做的用法、没做的 unix 调用。最后按类汇总：哪一类有几个没做的、几个软件撞上，
撞上的软件多的类排前面——成批做就从排前面的类做起。

底座答了「不认的类」（C0000003）的也收（开着 KEAINIE_BASE_VERBOSE，底座每种说一次「底座答了不认的类：调用 第 N 类」）：
真 Windows 对真没有的类也这样答，所以单列在最后，只当线索——v5-2 就是这样漏了 GetProcessTimes（查进程第 4 类），Python 的
time.process_time() 在底座上报错。

分类只看名字（系统调用的名字是公开的，Wine 的 ntuser.h、文档里都有）：代码里不认软件。
"""

import collections
import os
import re
import subprocess
import sys
import tempfile

# 名字里有这些字的归这一类（从上往下找第一条对上的）
CLASSES = [
    ("菜单、快捷键", r"Menu|Accelerator"),
    ("滚动条", r"Scroll"),
    ("摆窗口（挪、一批排、换父窗口）", r"MoveWindow|DeferWindowPos|SetParent|SetWindowPos|WindowPlacement|BeginDefer|EndDefer"),
    ("位图、画刷、字体（GDI）", r"^NtGdi|Gdi"),
    ("输入法", r"InputContext|Ime"),
    ("窗口和消息（其他）", r"^NtUser"),
    ("区域、语言", r"Locale|Language|Nls"),
    ("令牌、权限", r"Token|Privilege|Security"),
    ("进程、线程", r"Process|Thread"),
    ("文件、卷", r"File|Volume|Directory"),
    ("注册表", r"Key|Registry"),
]

LINE = re.compile(r"底座还没做(?:这个系统调用的这种用法：|这个系统调用：|这个 unix 调用：|这种 |\s*)(.+)")
CLASS_LINE = re.compile(r"底座答了不认的类：(\S+ 第 \d+ 类)")


def name_of(line):
    """「底座还没做…」那一行里没做的是什么：调用名，子号的写成「调用 的 子号名」"""
    m = LINE.search(line)
    if not m:
        return None
    rest = m.group(1)
    rest = re.sub(r"（[^）]*）\s*$", "", rest).strip()
    return rest or None


def class_of(name):
    call = name.split(" ")[0]
    whole = name
    for title, pattern in CLASSES:
        if re.search(pattern, call) or re.search(pattern, whole):
            return title
    return "其他"


def main():
    if len(sys.argv) < 4:
        print(__doc__)
        return 2
    base, ntdll, listing = sys.argv[1:4]
    logs = sys.argv[4] if len(sys.argv) > 4 else None
    if logs:
        os.makedirs(logs, exist_ok=True)
    hits = collections.defaultdict(set)  # 没做的 → 撞上的软件
    classes = collections.defaultdict(set)  # 不认的类 → 撞上的软件
    ends = {}
    # 家用完就删，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
    room = tempfile.TemporaryDirectory()
    home = os.environ.get("KEAINIE_HOME") or room.name
    for raw in open(listing, encoding="utf-8"):
        raw = raw.rstrip("\n")
        if not raw.strip() or raw.startswith("#"):
            continue
        who, folder, seconds, command = raw.split("\t")
        env = dict(os.environ, KEAINIE_HOME=home, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1", KEAINIE_BASE_VERBOSE="1")
        try:
            run = subprocess.run(
                [base, "--ntdll-start", ntdll, *command.split(" ")],
                cwd=folder,
                env=env,
                capture_output=True,
                timeout=float(seconds),
            )
            ends[who] = f"退出码 {run.returncode}"
            err = run.stderr
        except subprocess.TimeoutExpired as e:
            ends[who] = f"{seconds} 秒还在跑"
            err = e.stderr or b""
        text = err.decode("utf-8", "replace")
        if logs:
            with open(os.path.join(logs, who + ".err"), "w", encoding="utf-8") as f:
                f.write(text)
        for line in text.splitlines():
            name = name_of(line)
            if name:
                hits[name].add(who)
            m = CLASS_LINE.search(line)
            if m:
                classes[m.group(1)].add(who)
    print("== 每个软件 ==")
    for who, end in ends.items():
        n = sum(1 for names in hits.values() if who in names)
        c = sum(1 for names in classes.values() if who in names)
        print(f"{who}\t{end}\t没做的 {n} 个，答了不认的类 {c} 种")
    by_class = collections.defaultdict(dict)
    for name, whos in hits.items():
        by_class[class_of(name)][name] = whos
    order = sorted(by_class.items(), key=lambda kv: (-len(set().union(*kv[1].values())), -len(kv[1]), kv[0]))
    print("\n== 按类（撞上的软件多的在前） ==")
    for title, names in order:
        whos = set().union(*names.values())
        print(f"{title}\t{len(names)} 个\t{len(whos)} 个软件：{'、'.join(sorted(whos))}")
        for name, w in sorted(names.items(), key=lambda kv: (-len(kv[1]), kv[0])):
            print(f"    {name}\t{'、'.join(sorted(w))}")
    if classes:
        print("\n== 答了不认的类（真 Windows 对真没有的类也这样答，只当线索；查文档或问真 Windows 再定） ==")
        for name, w in sorted(classes.items(), key=lambda kv: (-len(kv[1]), kv[0])):
            print(f"    {name}\t{'、'.join(sorted(w))}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
