#!/bin/sh
# 列出 keainie 命令行静态链接的第三方 crate 和它们的许可证原文，输出到标准输出（B77b，ADR 0105）。MIT。
# 分发编好的程序（Keainie.app 里的 Helpers/keainie）要附上这些许可证；build-app.sh 把它放进 App。
# 后面再附自己写的 D3D12 和视频解码器（Contents/Resources/d3d12）静态带进去的 mingw-w64、GCC 运行库的（原文在 base/d3d12/licenses/，照官方仓库 v14.0.0、16.2.0 的）。
# 只算正常依赖（不算只给测试、构建用的）；哪个 crate 没带许可证文件就报错，不悄悄漏掉。
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
cargo metadata --format-version 1 --locked --filter-platform aarch64-apple-darwin | python3 -I -c '
import json, os, sys

m = json.load(sys.stdin)
packages = {p["id"]: p for p in m["packages"]}
nodes = {n["id"]: n for n in m["resolve"]["nodes"]}
root = next(p["id"] for p in m["packages"] if p["name"] == "keainie" and p["source"] is None)
seen, todo = set(), [root]
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    for d in nodes[i]["deps"]:
        if any(k["kind"] is None for k in d["dep_kinds"]):
            todo.append(d["pkg"])
external = sorted((packages[i] for i in seen if packages[i]["source"]), key=lambda p: (p["name"], p["version"]))
out = sys.stdout
out.write("Keainie 命令行（Keainie.app/Contents/Helpers/keainie）用到的第三方代码和许可证\n")
out.write("Third-party code in the keainie command line and its licenses\n\n")
out.write("Rust 标准库 / Rust standard library: MIT OR Apache-2.0, https://github.com/rust-lang/rust/blob/master/COPYRIGHT\n\n")
missing = []
for p in external:
    d = os.path.dirname(p["manifest_path"])
    files = sorted(f for f in os.listdir(d)
                   if f.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"))
                   and os.path.isfile(os.path.join(d, f)))
    if not files:
        missing.append(p["name"])
        continue
    out.write("=" * 72 + "\n")
    out.write("%s %s  (%s)\n" % (p["name"], p["version"], p["license"]))
    if p.get("repository"):
        out.write(p["repository"] + "\n")
    for f in files:
        out.write(f"\n--- {f} ---\n")
        with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
            out.write(fh.read().rstrip() + "\n")
    out.write("\n")
if missing:
    sys.exit("错误：这些 crate 没带许可证文件：" + ", ".join(missing))
'
printf '%s\n' "------------------------------------------------------------------------" "Keainie 自己写的 D3D12 和视频解码器（Keainie.app/Contents/Resources/d3d12，带了的话）静态链接的运行库" \
    "Runtime libraries linked into Keainie's own D3D12 and video decoder (Keainie.app/Contents/Resources/d3d12, when included)" \
    "mingw-w64, winpthreads: https://github.com/mingw-w64/mingw-w64 ; libgcc, libstdc++ (GPL-3.0 with the GCC Runtime Library Exception): https://gcc.gnu.org"
for f in mingw-w64-runtime winpthreads gcc-runtime-exception; do
    printf '\n--- %s ---\n' "$f"
    cat "$root/base/d3d12/licenses/$f.txt"
done
