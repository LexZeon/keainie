# SPDX-License-Identifier: LGPL-2.1-or-later
# 照 dispatchq-sanitize.py，直接取借来的函数。只写测试的包含文件，不改源码。
from pathlib import Path
from sys import argv

root = Path(argv[1]) / "dlls/comdlg32"
old = (root / "filedlg.c").read_text()
new = (root / "itemdlg.c").read_text()


def function(source, name):
    start = source.index(name)
    return source[start:source.index("\n}", start) + 3]


with Path(argv[2]).open("w") as out:
    for name in ["COMDLG32_Append", "COMDLG32_GetCanonicalPath"]:
        if "BOOL " + name + "(" in old:
            out.write(function(old, "BOOL " + name + "("))
        elif "void " + name + "(" in old:
            out.write(function(old, "void " + name + "("))
    out.write(function(old, "\nBOOL FILEDLG95_OnOpenMultipleFiles("))
