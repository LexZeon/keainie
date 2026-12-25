# SPDX-License-Identifier: MIT
"""从 answers.yml 一次运行的日志里取一段探路题的答案（window、game……），两版各一份，和仓库里存的比（ADR 0259）。

用法：python3 -I take-section.py <运行号> <段名> [输出文件夹] [--again=<运行号>] [--add [--each] [--only=<前缀>[,<前缀>…]]]

- 运行号也可以是存下来的日志文件（`gh run view <运行号> --log > 某个文件`）：一份 4 MB，同一次运行要看几遍时先存着。
- 段是日志里 `==== 答案 <段名> windows-20xx ====` 到 `==== 答案结束 ====` 之间；打印这两行的 echo 命令本身不算。
- 日志每行是「作业<tab>步骤<tab>时间 内容」，内容里本身可能有 tab：只按前两个 tab 切开，再去掉时间
  （ADR 0259 那一轮用 sed 切，答案里带 tab 的行切错了）。
- 写进 <输出文件夹>（默认当前文件夹）的 <段名>-windows-20xx.tsv，打出两版之间、和 tools/nt-answers/<段名>/windows-20xx.tsv 的不同。
  只看不改仓库里的答案：新题接进去、旧答案变了要不要换，看过再定。
- `--again=<另一次的运行号>`：两次运行逐题比，列出两次答得不一样的新题（存过的只说几道）。答案不稳的题不能当标准，
  加了 `--add` 也不插，插完再说一遍丢下了哪几道。
- 看过以后加 `--add` 再跑一次：两版都答了、存的答案里还没有的新题，两版答得一样的插进两份存的答案（接在程序打它前面那一题的后面，
  找不到前一题就放 `END` 那行前面）；两版答得不一样的不插、列出来（多半跟机器、时机有关，先改题）。旧题的答案变了的不动
  （ADR 0273：以前每轮手写一段 Python 插）。
- `--each`：两版答得不一样的也插，各存各的。只在两版 Windows 真的行为不同时用，所以要和 `--again` 一起给：同一版两次要一样。
- `--only=<前缀>`：只插名字以它开头的（如 `--only=Window/dd_`，几个用逗号隔开）。以前就有、时稳时不稳一直没存的老题，碰上某一遍两版恰好一样
  也会被插进去（ADR 0296 那一轮多插了 10 道 msgbox 的大小），只插这一轮新出的题要加它。
- 窗口题分三份跑（window.c 的 first、rest、last），三个记号（END、END_rest、END_last）要都在；缺了就是那一份半路没了，说出来，这时 `--add` 不插、答 1。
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
        elif on and text.endswith("==== 答案结束 ===="):
            # 程序打到一半没了，末行没换行，和记号粘在一起：那半行不能当答案
            print(f"== {on}：程序半路没了，最后打的是（不要这一行）：{text.removesuffix('==== 答案结束 ====')[:200]}")
            on = None
        elif on:
            got[on].append(text)
    return got


def key(line):
    return line.split("\t", 1)[0]


MARKS = {"window": ("END", "END_rest", "END_last")}  # 分几份跑的段，每一份跑完打的记号


def cut_short(run, name, got):
    """哪一版缺哪个记号，说出来；有缺的答真"""
    missing = [(v, m) for v in sorted(got) for m in MARKS.get(name, ()) if m not in {key(l) for l in got[v]}]
    for version, mark in missing:
        print(f"== 没跑完：运行 {run} 的 {version} 没有 {mark}，那一份半路没了")
    return bool(missing)


def log_of(run):
    if Path(run).is_file():
        return Path(run).read_text(encoding="utf-8", errors="replace")
    return subprocess.run(["gh", "run", "view", run, "--log"], capture_output=True, text=True, check=True).stdout


def shaky(got, again):
    """两次运行里，同一版答得不一样（或者有一次没答）的题"""
    bad = set()
    for version in got:
        first, second = ({key(l): l for l in one.get(version, []) if "\t" in l} for one in (got, again))
        bad |= {k for k in first.keys() | second.keys() if first.get(k) != second.get(k)}
    return bad


def add(repo, name, got, only, bad, each):
    """--add：把新题插进两份存的答案（见文件开头）。bad 是两次运行答得不一样的，不插"""
    versions = sorted(got)
    keyed = {v: {key(l): l for l in got[v] if "\t" in l} for v in versions}
    stores = {v: repo / "tools/nt-answers" / name / f"{v}.tsv" for v in versions}
    olds = {v: stores[v].read_text(encoding="utf-8").splitlines() for v in versions}
    have = set().union(*({key(l) for l in olds[v]} for v in versions))
    first = [key(l) for l in got[versions[0]] if "\t" in l]
    new = [k for k in dict.fromkeys(first) if k.startswith(only) and k not in have and k not in bad and all(k in keyed[v] for v in versions)]
    differ = [k for k in new if len({keyed[v][k] for v in versions}) != 1]
    seen = [k for k in dict.fromkeys(k for v in versions for k in keyed[v]) if k.startswith(only) and k not in have]
    unsure = [k for k in seen if k in bad]
    alone = [k for k in seen if k not in bad and not all(k in keyed[v] for v in versions)]
    put = new if each else [k for k in new if k not in differ]
    for v in versions:
        lines = olds[v]
        printed = [key(l) for l in got[v] if "\t" in l]
        for k in put:
            where = max((i for i, l in enumerate(lines) if key(l) == "END"), default=len(lines))
            for earlier in reversed(printed[: printed.index(k)]):  # 前一题也没存着，就再往前找
                at = [i for i, l in enumerate(lines) if key(l) == earlier]
                if at:
                    where = at[-1] + 1
                    break
            lines.insert(where, keyed[v][k])
        stores[v].write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"== 插进两份存的答案：{len(put)} 道新题")
    if differ:
        print(f"== 两版答得不一样的新题 {len(differ)} 道，{'各存各的' if each else '没插'}：" + " ".join(differ))
    if unsure:
        print(f"== 两次运行答得不一样的新题 {len(unsure)} 道，没插：" + " ".join(unsure))
    if alone:
        print(f"== 只有一版答了的新题 {len(alone)} 道，没插：" + " ".join(alone))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) < 2:
        sys.exit(__doc__)
    run, name = args[0], args[1]
    out = Path(args[2]) if len(args) > 2 else Path(".")
    options = {a.split("=", 1)[0]: a.partition("=")[2] for a in sys.argv[1:] if a.startswith("--")}
    unknown = options.keys() - {"--again", "--add", "--each", "--only"}
    if unknown or ("--each" in options and not options.get("--again")):
        sys.exit(f"不认识 {' '.join(unknown)}" if unknown else "--each 要和 --again=<另一次的运行号> 一起给")
    got = sections(log_of(run), name)
    if not got:
        sys.exit(f"运行 {run} 的日志里没有「答案 {name}」那一段")
    repo = Path(__file__).resolve().parents[2]
    have = set()  # 存过的题
    for version, lines in sorted(got.items()):
        (out / f"{name}-{version}.tsv").write_text("\n".join(lines) + "\n", encoding="utf-8")
        stored = repo / "tools/nt-answers" / name / f"{version}.tsv"
        old = stored.read_text(encoding="utf-8").splitlines() if stored.exists() else []
        have |= {key(l) for l in old}
        # 存的文件里行的次序可能和程序打的不一样（细节行放在后面），排好再比
        changes = difflib.unified_diff(sorted(old), sorted(lines), "存的", "这次", n=0, lineterm="")
        diff = [d for d in changes if d[:1] in "+-" and d[:3] not in ("+++", "---")]
        print(f"== {version}：{len(lines)} 行，和存的不同 {len(diff)} 处")
        for d in diff:
            print("  " + d[:200])
    short = cut_short(run, name, got)
    only, bad = tuple(options.get("--only", "").split(",")), set()
    if options.get("--again"):
        again = sections(log_of(options["--again"]), name)
        if again.keys() != got.keys():
            sys.exit("两次运行答的版本不一样多，没法比")
        short |= cut_short(options["--again"], name, again)
        bad = shaky(got, again)
        fresh = sorted(k for k in bad if k.startswith(only) and k not in have)
        print(f"== 两次运行答得不一样的：{len(bad)} 道，其中{'要插的' if any(only) else '没存过的'} {len(fresh)} 道"
              + ("：" + " ".join(fresh[:40]) if fresh else "") + (f" ……还有 {len(fresh) - 40} 道" if len(fresh) > 40 else ""))
    if "--add" in options:
        if short:
            sys.exit("有一半没跑完，不插：先看它停在哪道题")
        add(repo, name, got, only, bad, "--each" in options)
    versions = sorted(got)
    if len(versions) == 2:
        a, b = (dict(l.split("\t", 1) for l in got[v] if "\t" in l) for v in versions)
        differ = [k for k in sorted(a.keys() | b.keys()) if a.get(k) != b.get(k)]
        print(f"== 两版不一样的题：{len(differ)} 道" + (("：" + " ".join(differ[:20])) if differ else ""))


if __name__ == "__main__":
    main()
