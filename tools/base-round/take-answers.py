# SPDX-License-Identifier: MIT
"""把 answers.yml 两次运行里「只缺新题的答案」取出来，核对后接进标准答案（ADR 0252）。

用法：python3 -I take-answers.py <运行号 1> <运行号 2> [--write]

- 从两次运行的日志里（`gh run view --log`）取「和仓库里的标准答案比」那一步 diff 出来的新行（以 `> ` 开头）；
  windows-2022、windows-2025 两个作业，每个作业里先是 64 位（windows/）、再是 32 位（windows32/）。
- 同一版、同一种位数两次要一字不差，不一样就停（答案不稳的题不能当标准）；2022 和 2025、64 和 32 位不一样的照实打出来，各存各的。
- 有旧答案变了（日志里有「旧答案变了」）也停：那要人看。
- 带 --write 才写：新行接在各文件 END 那一行前面，已经有的题名不重复加。
"""
import re
import subprocess
import sys
from pathlib import Path

LINE = re.compile(r"^windows \(windows-(\d{4})\)\t和仓库里的标准答案比\t\S+ (.*)$")
HEAD = re.compile(r"^\d+(,\d+)?[acd]\d+(,\d+)?$")
KINDS = ("windows", "windows32", "start")


def new_lines(run):
    log = subprocess.run(["gh", "run", "view", run, "--log"], capture_output=True, text=True, check=True).stdout
    if "##[error]【旧答案变了】" in log:
        sys.exit(f"运行 {run} 里有旧答案变了，要人看")
    got, part = {}, {}
    for raw in log.splitlines():
        m = LINE.match(raw)
        if not m:
            continue
        version, text = m.group(1), m.group(2).rstrip("\r")
        if HEAD.match(text):
            part[version] = part.get(version, -1) + 1
            continue
        if text.startswith("> ") and version in part:
            got.setdefault((version, KINDS[part[version]]), []).append(text[2:])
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
        if a.get(key) != b.get(key):
            # 列出哪几道不一样，好决定是题不稳（改题）还是只差一次（再跑一次）
            first, second = a.get(key, []), b.get(key, [])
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
        x, y = a.get(("2022", kind), []), a.get(("2025", kind), [])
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
        fresh = [line for line in lines if line.split("\t", 1)[0] not in names]
        text[-2:-2] = fresh
        path.write_text("\n".join(text), encoding="utf-8")
        print(f"写进 {path.relative_to(answers.parent.parent)}：{len(fresh)} 道")


main()
