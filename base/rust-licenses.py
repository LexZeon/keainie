# SPDX-License-Identifier: LGPL-2.1-or-later
"""照 scripts/third-party-licenses.sh，从底座锁定的依赖中取许可和署名。"""
import json
from pathlib import Path
import sys

print("Rust 标准库（MIT OR Apache-2.0），https://github.com/rust-lang/rust/blob/master/COPYRIGHT")
for package in json.load(sys.stdin)["packages"]:
    if not package["source"]:
        continue
    print(package["name"], package["version"], package["license"], package["repository"])
    root = Path(package["manifest_path"]).parent
    licenses = [p for p in sorted(root.iterdir()) if p.is_file() and
                p.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE"))]
    if not licenses:
        sys.exit(f"{package['name']} 缺许可证")
    for path in licenses:
        print(path.name, path.read_text(encoding="utf-8"), sep="\n")
