# SPDX-License-Identifier: MIT
"""把 look.c 和几个安装包拼成一个 .c，拿去问真 Windows（tools/ask-windows/ask.sh 只收一个 .c）：ask.py <look.c> <写到哪.c> <安装包…>（python3 -I 跑）。"""
import base64
import os
import sys

source, out, *packages = sys.argv[1:]
with open(out, "w", encoding="utf-8") as file:
    file.write("#define PACKED 1\n")
    file.write(open(source, encoding="utf-8").read())
    for number, path in enumerate(packages):
        text = base64.b64encode(open(path, "rb").read()).decode()
        lines = "\n".join(f'"{text[at:at + 200]}"' for at in range(0, len(text), 200))
        file.write(f"\nstatic const char packed_{number}[] =\n{lines};\n")
    items = "".join(f'{{ L"{os.path.basename(path)}", packed_{number} }}, ' for number, path in enumerate(packages))
    file.write(f"\nstatic const Packed packed_items[] = {{ {items}{{ NULL, NULL }} }};\nstatic const Packed *packed_list(void) {{ return packed_items; }}\n")
