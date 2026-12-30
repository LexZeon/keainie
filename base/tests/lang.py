# SPDX-License-Identifier: LGPL-2.1-or-later
"""核对 langfmt.c 两种位数的输出。按 Win32 拉丁数字和 CLDR 分组核对，见 docs/research/lang.md。"""
import re
import sys
from pathlib import Path
from unicodedata import category


def check(rows):
    # common/main 的公历 yMd。只看年月日次序，允许 Win32 的前导零、方向符和分隔符。
    ymd = {"zh-CN", "zh-TW", "ja-JP", "ko-KR", "sv-SE", "hu-HU"}
    # latn 的 decimalFormats、symbols 和 supplementalData/currencyData/fractions。
    dot = {"de-DE", "es-ES", "pt-BR", "it-IT", "nl-NL", "da-DK", "ro-RO", "el-GR", "tr-TR", "vi-VN", "id-ID"}
    nbsp = {"sv-SE", "nb-NO", "fi-FI", "pl-PL", "cs-CZ", "hu-HU", "ru-RU", "uk-UA"}
    comma = {"zh-CN", "en-US", "zh-TW", "ja-JP", "ko-KR", "ar-EG", "he-IL", "hi-IN", "th-TH", "ms-MY"}
    # 金额取整的。hu-HU、id-ID 照 CLDR 也该取整，真 Windows 2025 带两位（localefmt.c 的 */format）
    zero = {"ja-JP", "ko-KR", "vi-VN"}
    expected = dot | nbsp | comma | {"fr-FR"}
    seen = set()
    for row in rows[1:]:
        locale, date, number, money = row.split("\t")
        order = [2026, 3, 7] if locale in ymd else [3, 7, 2026] if locale == "en-US" else [7, 3, 2026]
        if list(map(int, re.findall(r"\d+", date))) != order:
            raise SystemExit(f"{locale} 日期次序不符 {date!r}")
        sep = "." if locale in dot else "," if locale in comma else "\u00a0" if locale in nbsp else "\u202f"
        decimal = "." if locale in comma else ","
        groups = ["12", "34", "567"] if locale == "hi-IN" else ["1", "234", "567"]
        amount = sep.join(groups) + decimal + "89"
        if number != amount:
            raise SystemExit(f"{locale} 数字不符 {number!r}，预期 {amount!r}")
        rounded = sep.join(["1", "234", "568"]) if locale in zero else amount
        symbol = money.replace(rounded, "", 1).strip()
        if rounded not in money or not any(c.isalpha() or category(c) == "Sc" for c in symbol) or any(c.isdigit() for c in symbol):
            raise SystemExit(f"{locale} 金额不符 {money!r}，应含 {rounded!r} 和货币符号")
        seen.add(locale)
    if len(rows) != 31 or seen != expected or not rows[0].startswith("*") or rows[0][1:] not in rows[1:]:
        raise SystemExit(f"默认区域或地区清单不符 {rows[:1]} {seen ^ expected}")
    print("两种位数逐字相同，默认区域与指定地区一致，30 份日期、数字和金额通过")


if __name__ == "__main__":
    first, second = (Path(name).read_bytes() for name in sys.argv[1:])
    if first != second:
        raise SystemExit("两种位数的答案不同")
    check(first.decode("utf-8").splitlines())
