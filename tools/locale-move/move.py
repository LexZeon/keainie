# SPDX-License-Identifier: MIT
"""把 Codex T-270 表里「搬」的那几行接进两份语言文件（ADR 0213 主线搬字，流程改进日志的五步清单第 ③ 步）。

    python3 -I tools/locale-move/move.py <表.tsv>                     各个源文件还剩几句没搬
    python3 -I tools/locale-move/move.py <表.tsv> <源文件> [--after <键>] [--write]
    python3 -I tools/locale-move/move.py <源文件> [--after <键>] [--write]       表从桥上 成品/T-270 里找列了这个文件的那一份

- 表是桥上 `成品/T-270/*.tsv`：列是 行号、处理、键名、中文原文、中文模板、英文模板、占位符与说明；
  模板已经是 .strings 的写法（`\\"`、`\\\\`、`%%`），照抄。
- 只挑「行号」是 `<源文件>:` 开头、「处理」是「搬」、两份语言文件里都还没有的键（几处共用的键搬过一次就不再搬）。
- 不带 --write 只打出来：两份语言文件要加的、`Words` 的字段、`texts.rs` 里取字的那几行。
- --write 接在 `--after` 那个键的下一行（两份文件都要有它），注释是「占位符与说明」的第一句，最后 `plutil -lint`。
- 还打出源文件里每个 `pub fn` 在别的 .rs 里被调用了几处，好定怎么接字：调用处少的加 `_with` 版本、命令行传字（env.rs 那样）；
  多的让出错带类型，命令行打印时在 `texts::error_text` 里换字（paths.rs、winpath.rs 那样，ADR 0260）；
  调用 10 处以上的还打出核心库里 `Words::default()` 那一块的中文原文。
"""
import re
import csv
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
FILES = {lang: ROOT / f"locales/{lang}.lproj/Localizable.strings" for lang in ("zh-Hans", "en")}
TABLES = pathlib.Path.home() / "Desktop/codex-沟通桥/研究成果/Codex/成品/T-270"


def table_for(source):
    """桥上哪份表列了 `source`（短名字或完整路径都认）：手册里的命令只写源文件时，不用先翻是哪份表"""
    found = []
    for table in sorted(TABLES.glob("*.tsv")):
        names = {r["行号"].split(":")[0] for r in rows(table)}
        if any(source == n or source.endswith("/" + n) for n in names):
            found.append(table)
    return found


def rows(table):
    with open(table, encoding="utf-8", newline="") as f:
        return [r for r in csv.DictReader(f, delimiter="\t") if r.get("处理") == "搬"]


def known():
    keys = {}
    for lang, path in FILES.items():
        keys[lang] = {line.split('"')[1] for line in path.read_text(encoding="utf-8").splitlines() if line.startswith('"')}
    return keys


def chinese_values():
    """中文语言文件里已有的字（去掉前后的换行和 `=`）：换了键名搬过的，表里的中文模板在这里找得到"""
    values = {}
    for line in FILES["zh-Hans"].read_text(encoding="utf-8").splitlines():
        if line.startswith('"') and '" = "' in line:
            key, value = line.split('" = "', 1)
            values.setdefault(trimmed(value.rsplit('";', 1)[0]), key[1:])
    return values


def trimmed(template):
    return template.replace("\\n", "").strip(" =")


def note(text):
    first = text.split("。")[0].split("【")[0].strip()
    return first[:80].replace("*/", "* /")


def callers(source):
    """源文件里每个 pub fn 在别的 .rs 里被调用了几处（按名字数，粗的）"""
    found = [p for p in ROOT.glob("crates/*/src/**/*.rs") if p.name == source]
    if len(found) != 1:
        return 0
    names = re.findall(r"^\s*pub fn (\w+)", found[0].read_text(encoding="utf-8"), re.M)
    others = [p.read_text(encoding="utf-8") for p in ROOT.glob("crates/**/*.rs") if p != found[0]]
    counts = {n: sum(len(re.findall(rf"\b{n}\(", text)) for text in others) for n in names}
    total = sum(counts.values())
    print(f"== {source} 的 pub fn 在别处被调用 {total} 处：" + "、".join(f"{n} {c}" for n, c in counts.items() if c))
    print("   （少的加 _with、命令行传字；多的出错带类型、在 texts::error_text 换字，ADR 0260）")
    return total


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    flags = argv
    if not args:
        print(__doc__)
        return 2
    # 只给了源文件（ADR 0213 第二十四轮那一次手册里的命令就这样写，以前把 .rs 当表读、什么都不说就退出 0）
    if not args[0].endswith(".tsv"):
        found = table_for(args[0])
        if len(found) != 1:
            print(f"{args[0]} 不是表；桥上 {TABLES} 里列了它的表有 {len(found)} 份：" + "、".join(t.name for t in found))
            return 1
        print(f"（表是 {found[0]}）")
        args = [str(found[0])] + args
    table = args[0]
    if not rows(table):
        print(f"{table} 里没有「处理」是「搬」的行：不是 T-270 的表，或者列名不对")
        return 1
    have = known()
    todo = [r for r in rows(table) if r["键名"] not in have["zh-Hans"] or r["键名"] not in have["en"]]
    if len(args) == 1:
        # 换了键名搬过的（ADR 0213 搬 regfile.rs 时用的是 core.regfile.error.*）单独列出来，不算没搬
        values = chinese_values()
        left, renamed = {}, {}
        for r in todo:
            elsewhere = values.get(trimmed(r["中文模板"]))
            if elsewhere:
                renamed[r["键名"]] = elsewhere
            else:
                left.setdefault(r["行号"].split(":")[0], set()).add(r["键名"])
        for source, keys in sorted(left.items(), key=lambda kv: -len(kv[1])):
            print(f"{source}\t还剩 {len(keys)} 个键：" + "、".join(sorted(keys)))
        for key, elsewhere in sorted(renamed.items()):
            print(f"（{key} 换了键名搬过：{elsewhere}）")
        return 0
    # 表里写的是 lnk.rs、diagnose/explain.rs 这样的短名字；给完整路径（crates/keainie-core/src/lnk.rs）也认。
    # 表里压根没有的说没有，不说「搬完了」（ADR 0213 第二十三轮那一次手册里的命令写成完整路径，看着像搬完了）
    given = args[1]
    names = sorted({r["行号"].split(":")[0] for r in rows(table)})
    matching = [n for n in names if given == n or given.endswith("/" + n)]
    if not matching:
        print(f"表里没有 {given}：表里的文件是 " + "、".join(names))
        return 1
    source = max(matching, key=len)
    picked, seen = [], set()
    for r in todo:
        if r["行号"].split(":")[0] == source and r["键名"] not in seen:
            seen.add(r["键名"])
            picked.append(r)
    if not picked:
        print(f"{source} 没有要搬的了")
        return 0
    for lang, column in (("zh-Hans", "中文模板"), ("en", "英文模板")):
        print(f"== {lang}")
        for r in picked:
            print(f'/* {note(r["占位符与说明"])} */\n"{r["键名"]}" = "{r[column]}";')
    calls = callers(source)
    print("== Words 的字段（texts.rs 里 say 的那一行）")
    for r in picked:
        field = r["键名"].rsplit(".", 1)[1]
        print(f'    pub {field}: String,    // {r["行号"]} {r["中文原文"][:40]}')
        print(f'        {field}: say("{r["键名"]}"),')
    if calls >= 10:
        # 调用多、出错要带类型的（ADR 0260）：核心库里 Words::default() 留中文原文，照抄就和以前一字不差
        print("== Words::default()（核心库里留的中文原文，带类型的出错照它说）")
        for r in picked:
            field = r["键名"].rsplit(".", 1)[1]
            print(f'            {field}: owned("{r["中文模板"]}"),')
    if "--write" not in flags:
        print("（没写；加 --after <键> --write 才写）")
        return 0
    try:
        after = flags[flags.index("--after") + 1]
    except (ValueError, IndexError):
        print("--write 要和 --after <键> 一起用")
        return 2
    for lang, column in (("zh-Hans", "中文模板"), ("en", "英文模板")):
        path = FILES[lang]
        lines = path.read_text(encoding="utf-8").split("\n")
        at = [i for i, line in enumerate(lines) if line.startswith(f'"{after}" = ')]
        if len(at) != 1:
            print(f"{path.relative_to(ROOT)} 里找不到唯一的 {after}")
            return 1
        block = []
        for r in picked:
            block += [f'/* {note(r["占位符与说明"])} */', f'"{r["键名"]}" = "{r[column]}";']
        lines[at[0] + 1 : at[0] + 1] = block
        path.write_text("\n".join(lines), encoding="utf-8")
        print(f"写进 {path.relative_to(ROOT)}：{len(picked)} 个键")
    return subprocess.run(["plutil", "-lint", *map(str, FILES.values())]).returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
