# SPDX-License-Identifier: MIT
"""数 Rust 代码里还有几句写死的中文没搬进语言文件（ADR 0213 主线搬字；B116 每个主线轮开头先跑它）。

    python3 -I tools/locale-move/left.py            每个文件还剩几句、一共几句
    python3 -I tools/locale-move/left.py --show     每句的行号和开头
    python3 -I tools/locale-move/left.py --check    还有就退出 1（check.sh 用：2026-12-18 第二十九轮搬完了，以后新写的界面文字直接进语言文件）

不算的：
- `#[cfg(test)]` 以后（测试里的中文是拿来比的）；
- `//` 开头的注释行，行尾写了 `// 不是界面文字` 的；
- `impl Default for Words` 那一块：那是中文原文，命令行按用户的语言另取一份交进来（env.rs、regfile.rs 那样）；
- 运行时、组件表里的 `note:`（连着几行续写的也算一句）：说明照 `wine.note.<id>` 取，代码里的是中文原文、新加的还没翻时的退路；
  环境设置表（`PREFIX_SETTINGS`）的 `what:` 一样，照 `wine.setting.<版本>` 取（`what:` 单独一行、字串在下一行的也认）。
- [`KEPT`] 里的：定好了各种语言都一样的记号，单独列出来。
只认 `"…"` 字串里有汉字的；`r"…"` 和跨行的字串当一句数到开头那一行。
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
# 定好了各种语言都一样、故意留在代码里的（文件, 那一句）：
# 运行日志开头这一段的头尾两行，诊断报告按它们认，哪种语言写的日志都要认得（ADR 0213 第十六轮，Codex T-270）；
# 日志和诊断报告里抹掉以后留的记号（ADR 0213「诊断报告」）
KEPT = {
    ("crates/keainie-core/src/runlog.rs", t)
    for t in ["==== Keainie 启动记录 ====", "==== 下面是程序的输出 ====", "<隐藏>", "<已隐藏>", "<邮箱>", "<用户名>"]
}
HAN = re.compile(r"[\u4e00-\u9fff]")
STRING = re.compile(r'"((?:[^"\\]|\\.)*)"')


def left(path):
    """`path` 里还写死的中文句子：[(行号, 那一句)]"""
    found = []
    in_default = False
    in_note = False
    for no, line in enumerate(path.read_text(encoding="utf-8").split("\n"), 1):
        text = line.strip()
        if text.startswith("#[cfg(test)]"):
            break
        if in_default:
            in_default = not line.startswith("}")
            continue
        if text.startswith("impl Default for Words"):
            in_default = True
            continue
        if in_note:
            in_note = text.endswith("\\")
            continue
        if text.startswith("note:") or text.startswith("what:"):
            in_note = text.endswith("\\") or text == "what:"
            continue
        if text.startswith("//") or "不是界面文字" in line:
            continue
        for m in STRING.finditer(line):
            if HAN.search(m.group(1)):
                found.append((no, m.group(1)))
    return found


def main():
    show = "--show" in sys.argv[1:]
    total = kept = 0
    for path in sorted((ROOT / "crates").glob("*/src/**/*.rs")):
        name = str(path.relative_to(ROOT))
        found = [(no, t) for no, t in left(path) if (name, t) not in KEPT]
        kept += len(left(path)) - len(found)
        if not found:
            continue
        total += len(found)
        print(f"{path.relative_to(ROOT)}\t{len(found)}")
        if show:
            for no, text in found:
                print(f"  {no}\t{text[:80]}")
    print(f"一共\t{total}")
    print(f"定好了各种语言一样、留着的\t{kept}")
    if "--check" in sys.argv[1:] and total:
        print("这些中文写死在代码里了：放进 locales/ 的两份语言文件，用 Words、texts 取（ADR 0213）；--show 看是哪几句", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
