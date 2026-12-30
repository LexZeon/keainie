# SPDX-License-Identifier: MIT
"""数 Rust 代码里的写死中文，也查 Swift、命令行、底座把各语言的文字交给用户的地方（ADR 0213 主线搬字；B116 每个主线轮开头先跑它）。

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


# ADR 0213 第三十轮：只看把话交给人看的地方。不能扫底座所有字串，
# 例如控制台内容、Windows 返回值、系统调用名和调试日志都不是我们能翻的。
SWIFT = re.compile(
    r'(?:\b(?:title|withTitle|checkboxWithTitle|labelWithString|wrappingLabelWithString)\s*:|'
    r'\.(?:title|messageText|informativeText|message|prompt|toolTip|stringValue|placeholderString)\s*=|'
    r'\b(?:translatedButton|appendChoice|setAccessibilityLabel|alert)\s*\()\s*"([^"]+)"')
OUTPUT = re.compile(
    r'\b(?:e?print(?:ln)?!|bail!|anyhow!|context|ok_or|Err|Error::Unsupported|Error::Missing)\s*\(\s*'
    r'(?:format!\(\s*)?"([^"]+)"')
COCOA = re.compile(
    r'(?:pasteboard::string\(\w+,\s*|\b(?:title|messageText|informativeText|toolTip|body)\s*=\s*@?|'
    r'\b(?:setTitle|addButtonWithTitle|setMessageText|setInformativeText|setToolTip):\s*@)"([^"]+)"')
KEY = re.compile(r'\b(?:say!|text|failed|gone|Error::Unsupported)\(\s*"((?:base|shell|printer)\.[\w.]+)"')


def visible(name, code, keys):
    """只收直接交给界面、报错或终端的字面量。参数里的标识符不算，跨行的调用也查。"""
    swift = name.endswith(".swift")
    host = name.startswith("base/")
    cocoa = host and ("/cocoa/" in name or name.endswith("cocoa.rs"))
    command = not host or pathlib.Path(name).name in {
        "cli.rs", "main.rs", "static_main.rs", "shells.rs", "runtime_registry.rs", "load.rs", "run.rs",
        "module.rs", "blocks.rs", "api_sets.rs",
    }
    if not swift:
        code = re.split(r'(?m)^#\[cfg\(test\)\]\s*(?:pub\(crate\) )?mod tests\b', code, 1)[0]
    lines = []
    for line in code.splitlines():
        if line.lstrip().startswith("//") or "// 不是界面文字" in line:
            line = ""
        # 以「底座：」开头的是调试日志。结构化输出里的 asking 等代号也是协议（ADR 0320）。
        if host and re.search(r'eprintln!\("底座(?:：|\[)', line):
            line = ""
        lines.append(line)
    code = "\n".join(lines)
    patterns = [SWIFT] if swift else ([OUTPUT] if command else [])
    if cocoa:
        patterns.append(COCOA)
    if host and not command and (cocoa or "/print" in name or "/conpty" in name or name.endswith("leaving.rs")):
        patterns.append(re.compile(r'(?<!e)\bprint(?:ln)?!\(\s*"([^"]+)"'))
    for pattern in patterns:
        for m in pattern.finditer(code):
            value = m[1]
            # 台子用制表符分列的回答，调用方要逐字认。
            if host and (value in keys or (value.startswith("MacInput/") and r"\t" in value)):
                continue
            # 只剩格式化的参数、缩进、版本号、产品名或快捷键的不是句子。
            bare = re.sub(r'\{[^{}]*\}|\\[nrt]|\\\([^)]*\)', '', value).strip()
            if swift and (HAN.search(value) or "：" in bare):
                yield code.count("\n", 0, m.start()) + 1, value
                continue
            if bare in {"Keainie", "keainie", "v", "integrity_check:"} or not any(c.isalpha() for c in bare):
                continue
            yield code.count("\n", 0, m.start()) + 1, value
    if host:
        for m in KEY.finditer(code):
            if m[1] not in keys:
                yield code.count("\n", 0, m.start()) + 1, "缺键 " + m[1]


def interface():
    host = ROOT / "base/crates/host"
    zh = host / "locales/zh-Hans.lproj/Localizable.strings"
    keys = set(re.findall(r'^"([^"]+)"\s*=', zh.read_text(encoding="utf-8"), re.M))
    files = list((ROOT / "apps/macos").glob("*.swift"))
    files += list((ROOT / "crates").glob("*/src/**/*.rs"))
    for ext in ("rs", "m"):
        files += list((host / "src").rglob("*." + ext))
    for path in sorted(files):
        name = str(path.relative_to(ROOT))
        for no, what in visible(name, path.read_text(encoding="utf-8"), keys):
            yield name, no, what


def self_test():
    # 回归样例里故意混进协议、日志、测试和交给程序的原话，别把它们当成漏翻。
    examples = [
        ("apps/macos/New.swift", 'window.title = "Keainie：\\(name)"\nbutton.title = tr("hello")', 1),
        ("apps/macos/New.swift", 'NSButton(title: "Start", target: nil, action: nil)', 1),
        ("crates/sample/src/lib.rs", 'bail!(\n "运行时 {} 不支持 DXMT", id);', 1),
        ("crates/sample/src/lib.rs", 'println!("Try again");\n#[cfg(test)]\nmod tests { bail!("Test"); }', 1),
        ("base/crates/host/src/cli.rs", 'println!("{}\\t{}", pid, name); return Err("Bad input".into());', 1),
        ("base/crates/host/src/cocoa/dock.rs", 'pasteboard::string(r, "Paste"); pasteboard::string(r, "v");', 1),
        ("base/crates/host/src/cocoa/tray.m", 'content.title = @"提醒"; content.body = message;', 1),
        ("base/crates/host/src/cocoa/console.m", 'fprintf(stderr, "底座：诊断");', 0),
        ("base/crates/host/src/cocoa/new.rs", 'say!("base.unknown")', 1),
    ]
    for name, example, n in examples:
        found = list(visible(name, example, set()))
        if len(found) != n:
            sys.exit(f"界面文字检查自测没过：{name} {example}，找到 {found}")


def main():
    if "--check" in sys.argv[1:]:
        self_test()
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
    for name, no, what in interface():
        print(f"{name}:{no}\t{what[:80]}")
        total += 1
    print(f"一共\t{total}")
    print(f"定好了各种语言一样、留着的\t{kept}")
    if "--check" in sys.argv[1:] and total:
        print("检查界面文字和键：放进对应的 locales/，用 tr、Words、texts 取（ADR 0213）；--show 看是哪几句", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
