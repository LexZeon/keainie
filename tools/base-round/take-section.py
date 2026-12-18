# SPDX-License-Identifier: MIT
"""从 answers.yml 一次运行的日志里取一段探路题的答案（window、game……），两版各一份，和仓库里存的比（ADR 0259）。

用法：python3 -I take-section.py <运行号> <段名> [输出文件夹] [--add [--only=<前缀>]]

- 段是日志里 `==== 答案 <段名> windows-20xx ====` 到 `==== 答案结束 ====` 之间；打印这两行的 echo 命令本身不算。
- 日志每行是「作业<tab>步骤<tab>时间 内容」，内容里本身可能有 tab：只按前两个 tab 切开，再去掉时间
  （ADR 0259 那一轮用 sed 切，答案里带 tab 的行切错了）。
- 写进 <输出文件夹>（默认当前文件夹）的 <段名>-windows-20xx.tsv，打出两版之间、和 tools/nt-answers/<段名>/windows-20xx.tsv 的不同。
  只看不改仓库里的答案：新题接进去、旧答案变了要不要换，看过再定。
- 看过以后加 `--add` 再跑一次：两版都答了、存的答案里还没有的新题，两版答得一样的插进两份存的答案（`END` 那行前面，照程序打的次序）；
  两版答得不一样的不插、列出来（多半跟机器、时机有关，先改题）。旧题的答案变了的不动（ADR 0273：以前每轮手写一段 Python 插）。
- `--only=<前缀>`：只插名字以它开头的（如 `--only=Window/dd_`）。以前就有、时稳时不稳一直没存的老题，碰上某一遍两版恰好一样
  也会被插进去（ADR 0296 那一轮多插了 10 道 msgbox 的大小），只插这一轮新出的题要加它。
"""
import difflib
import subprocess
import sys
from pathlib import Path


def sections(log, name):
    got, on = {}, None
    for raw in log.splitlines():
        parts = raw.split("\t", 2)
        if len(parts) < 3:
            continue
        text = parts[2].split(" ", 1)[1] if " " in parts[2] else ""
        text = text.rstrip("\r")
        if text.startswith(f"==== 答案 {name} windows-") and text.endswith(" ===="):
            on = text.split()[3]
            got[on] = []
        elif on and text == "==== 答案结束 ====":
            on = None
        elif on:
            got[on].append(text)
    return got


def add(repo, name, got, only=""):
    """--add：新题里两版答得一样的插进两份存的答案的 END 前面（见文件开头）"""
    versions = sorted(got)
    key = lambda line: line.split("\t", 1)[0]
    keyed = {v: {key(l): l for l in got[v] if "\t" in l} for v in versions}
    stores = {v: repo / "tools/nt-answers" / name / f"{v}.tsv" for v in versions}
    olds = {v: stores[v].read_text(encoding="utf-8").splitlines() for v in versions}
    have = set().union(*({key(l) for l in olds[v]} for v in versions))
    first = [key(l) for l in got[versions[0]] if "\t" in l]
    new = [k for k in first if k.startswith(only) and k not in have and all(k in keyed[v] for v in versions)]
    same = [k for k in new if len({keyed[v][k] for v in versions}) == 1]
    differ = [k for k in new if k not in same]
    for v in versions:
        lines = olds[v]
        end = max(i for i, l in enumerate(lines) if key(l) == "END")
        lines[end:end] = [keyed[v][k] for k in same]
        stores[v].write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"== 插进两份存的答案：{len(same)} 道新题" + (f"；两版答得不一样、没插的 {len(differ)} 道：" + " ".join(differ) if differ else ""))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) < 2:
        sys.exit(__doc__)
    run, name = args[0], args[1]
    out = Path(args[2]) if len(args) > 2 else Path(".")
    log = subprocess.run(["gh", "run", "view", run, "--log"], capture_output=True, text=True, check=True).stdout
    got = sections(log, name)
    if not got:
        sys.exit(f"运行 {run} 的日志里没有「答案 {name}」那一段")
    repo = Path(__file__).resolve().parents[2]
    for version, lines in sorted(got.items()):
        (out / f"{name}-{version}.tsv").write_text("\n".join(lines) + "\n", encoding="utf-8")
        stored = repo / "tools/nt-answers" / name / f"{version}.tsv"
        old = stored.read_text(encoding="utf-8").splitlines() if stored.exists() else []
        # 存的文件里行的次序可能和程序打的不一样（细节行放在后面），排好再比
        changes = difflib.unified_diff(sorted(old), sorted(lines), "存的", "这次", n=0, lineterm="")
        diff = [d for d in changes if d[:1] in "+-" and d[:3] not in ("+++", "---")]
        print(f"== {version}：{len(lines)} 行，和存的不同 {len(diff)} 处")
        for d in diff:
            print("  " + d[:200])
    if "--add" in sys.argv[1:]:
        only = next((a.split("=", 1)[1] for a in sys.argv[1:] if a.startswith("--only=")), "")
        add(repo, name, got, only)
    versions = sorted(got)
    if len(versions) == 2:
        a, b = (dict(l.split("\t", 1) for l in got[v] if "\t" in l) for v in versions)
        differ = [k for k in sorted(a.keys() | b.keys()) if a.get(k) != b.get(k)]
        print(f"== 两版不一样的题：{len(differ)} 道" + (("：" + " ".join(differ[:20])) if differ else ""))


if __name__ == "__main__":
    main()
