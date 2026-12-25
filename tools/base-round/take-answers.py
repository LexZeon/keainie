# SPDX-License-Identifier: MIT
"""把 answers.yml 两次运行里「只缺新题的答案」取出来，核对后接进标准答案（ADR 0252）。

用法：python3 -I take-answers.py <运行号 1> <运行号 2> [--write]

- 从两次运行的日志里（`gh run view --log`）取「和仓库里的标准答案比」那一步 diff 出来的新行（以 `> ` 开头）；
  windows-2022、windows-2025 两个作业，每个作业里先是 64 位（windows/）、再是 32 位（windows32/）。
- 同一版、同一种位数两次要一字不差，不一样就停（答案不稳的题不能当标准）；2022 和 2025、64 和 32 位不一样的照实打出来，各存各的。
- 有旧答案变了（日志里有「旧答案变了」）也停：那要人看。
- 带 --write 才写：新行照 diff 的头插（`945a946,953` 是接在存着的第 945 行后面；数行时和比的时候一样跳过 `info_` 开头的），
  新题在探针中间的也和输出一样的次序（比的时候按次序，以前一律接在 END 前面，下一次就报旧答案变了，v5-16）；已经有的题名不重复加。
- 哪一段是哪种答案看段后面那行「【只缺新题的答案】windows：…」。
"""
import re
import subprocess
import sys
from pathlib import Path

# 步骤的名字有时是 UNKNOWN STEP（gh 没拿到各步的起止），那一步从哪开始就看它的脚本头一行
LINE = re.compile(r"^windows \(windows-(\d{4})\)\t(和仓库里的标准答案比|UNKNOWN STEP)\t\S+ (.*)$")
GROUP = re.compile(r"^##\[group\]Run (.*)")
HEAD = re.compile(r"^\d+(,\d+)?[acd]\d+(,\d+)?$")
KINDS = ("windows", "windows32", "start")
WARNED = re.compile(r"【只缺新题的答案】(\w+)：")


def new_lines(run):
    log = subprocess.run(["gh", "run", "view", run, "--log"], capture_output=True, text=True, check=True).stdout
    if "##[error]【旧答案变了】" in log:
        sys.exit(f"运行 {run} 里有旧答案变了，要人看")
    got, pending, after, comparing = {}, {}, {}, {}
    for raw in log.splitlines():
        m = LINE.match(raw)
        if not m:
            continue
        version, step, text = m.group(1), m.group(2), m.group(3).rstrip("\r")
        if step == "UNKNOWN STEP":
            if group := GROUP.match(text):
                comparing[version] = group.group(1).startswith("same=0")
            if not comparing.get(version):
                continue
        if HEAD.match(text):
            # 只该有插入（a）：改了、删了的是旧答案变了，上面已经停了
            after[version] = int(text.split("a")[0]) if "a" in text and text.split("a")[0].isdigit() else -1
            continue
        if text.startswith("> ") and version in after:
            pending.setdefault(version, []).append((after[version], text[2:]))
            continue
        kind = WARNED.search(text)
        if kind and kind.group(1) in KINDS:
            got[(version, kind.group(1))] = pending.pop(version, [])
    return got


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) != 2:
        sys.exit(__doc__)
    a, b = new_lines(args[0]), new_lines(args[1])
    if not a:
        sys.exit("两次运行里都没有新答案")
    unstable = False
    for key in sorted(set(a) | set(b)):
        if [line for _, line in a.get(key, [])] != [line for _, line in b.get(key, [])]:
            # 列出哪几道不一样，好决定是题不稳（改题）还是只差一次（再跑一次）
            first, second = [line for _, line in a.get(key, [])], [line for _, line in b.get(key, [])]
            print(f"{key[0]} {key[1]}：两次不一样，不当标准（{len(first)}、{len(second)} 道）")
            for p, q in zip(first, second):
                if p != q:
                    print(f"  一 {p[:220]}\n  二 {q[:220]}")
            unstable = True
            continue
        print(f"{key[0]} {key[1]}：{len(a[key])} 道，两次一样")
    if unstable:
        sys.exit("有两次不一样的，没写")
    for kind in ("windows", "windows32"):
        x, y = [line for _, line in a.get(("2022", kind), [])], [line for _, line in a.get(("2025", kind), [])]
        diff = [(p, q) for p, q in zip(x, y) if p != q]
        print(f"{kind} 2022、2025：{'一样' if not diff and len(x) == len(y) else f'{len(diff)} 道不一样'}")
        for p, q in diff[:8]:
            print(f"  2022 {p[:150]}\n  2025 {q[:150]}")
    if "--write" not in sys.argv:
        print("（没写；加 --write 才接进标准答案）")
        return
    answers = Path(__file__).resolve().parents[1] / "nt-answers"
    for (version, kind), lines in sorted(a.items()):
        if kind == "start":
            continue
        path = answers / kind / f"windows-{version}.tsv"
        text = path.read_text(encoding="utf-8").split("\n")
        if text[-1] != "" or text[-2] != "END\tok":
            sys.exit(f"{path} 最后不是 END")
        names = {line.split("\t", 1)[0] for line in text}
        fresh = [(at, line) for at, line in lines if line.split("\t", 1)[0] not in names]
        # 比的时候数的第 n 行在文件里是第几行（跳过 info_ 开头的）
        counted = [i for i, line in enumerate(text) if line and not line.startswith("info_")]
        for at, line in reversed(fresh):
            where = 0 if at == 0 else counted[at - 1] + 1 if at <= len(counted) else len(text) - 2
            text.insert(where, line)
        path.write_text("\n".join(text), encoding="utf-8")
        print(f"写进 {path.relative_to(answers.parent.parent)}：{len(fresh)} 道")


main()
