#!/bin/bash
# SPDX-License-Identifier: MIT
# 真程序的靶子（ADR 0241，用户 2026-12-14 同意下载 Lua 和 SQLite）：从官网下载源码，核对官网给的校验值，编成 x86_64 的 Windows 程序。
# 源码和编出来的程序都不进仓库，只放在给的工作文件夹里。
#
# 用法：tools/real-programs/build.sh <工作文件夹>
#   编译器默认 x86_64-w64-mingw32-gcc，用 CC 换（真 Windows 上是 gcc）。下载过、校验值对的不再下。
#   做完工作文件夹里有：downloads/（下载的包）、src/（解开的源码）、bin/lua.exe、bin/sqlite3.exe、lua-tests/（Lua 的官方测试）
set -euo pipefail
if [ $# -ne 1 ]; then
    echo "用法：$0 <工作文件夹>" >&2
    exit 2
fi
work=$1
cc=${CC:-x86_64-w64-mingw32-gcc}
python=${PYTHON:-$(command -v python3 || command -v python)}

# 版本和校验值照官网的下载页（lua.org/download.html、lua.org/tests/ 给 sha256，sqlite.org/download.html 给 SHA3-256）
lua="lua-5.5.1"
lua_sha256=1c4b4068d67061f2a2231ad2b5422e77acea1487ea9890f6320af614f4373dce
lua_tests="lua-5.5.1-tests"
lua_tests_sha256=da07b543872dc0bb2ff12aabd0c248578d78df3eb6b67efdc537a46d455c7f31
sqlite="sqlite-amalgamation-3550000"
sqlite_sha3=d1ae05ff834bde94ce8d795034d3727ea12fae09711b96703539ba580b824214

mkdir -p "$work/downloads" "$work/src" "$work/bin"

# 文件的哈希：sha256 或 sha3_256
digest() {
    "$python" -I -c 'import hashlib, sys; print(hashlib.new(sys.argv[1], open(sys.argv[2], "rb").read()).hexdigest())' "$1" "$2"
}

# 下载一个包，校验值不对就删掉、停下
fetch() {
    local url=$1 file=$work/downloads/$2 kind=$3 want=$4
    if [ ! -f "$file" ] || [ "$(digest "$kind" "$file")" != "$want" ]; then
        curl -sfL --max-time 300 -o "$file" "$url"
    fi
    if [ "$(digest "$kind" "$file")" != "$want" ]; then
        rm -f "$file"
        echo "校验值不对：$url" >&2
        exit 1
    fi
}

fetch "https://www.lua.org/ftp/$lua.tar.gz" "$lua.tar.gz" sha256 "$lua_sha256"
fetch "https://www.lua.org/tests/$lua_tests.tar.gz" "$lua_tests.tar.gz" sha256 "$lua_tests_sha256"
fetch "https://www.sqlite.org/2026/$sqlite.zip" "$sqlite.zip" sha3_256 "$sqlite_sha3"

# 解包用 Python（真 Windows 的 Git Bash 不一定有 unzip）；包里的路径不许跑出 src/
"$python" -I - "$work/downloads" "$work/src" "$lua.tar.gz" "$lua_tests.tar.gz" "$sqlite.zip" <<'PYEOF'
import os, sys, tarfile, zipfile
downloads, target = sys.argv[1], os.path.realpath(sys.argv[2])
for name in sys.argv[3:]:
    path = os.path.join(downloads, name)
    archive = tarfile.open(path) if name.endswith(".tar.gz") else zipfile.ZipFile(path)
    names = archive.getnames() if isinstance(archive, tarfile.TarFile) else archive.namelist()
    for member in names:
        if not os.path.realpath(os.path.join(target, member)).startswith(target + os.sep):
            sys.exit(f"包里的路径跑出去了：{name}：{member}")
    archive.extractall(target)
PYEOF

# Lua：照它 Makefile 里的核心和库，加上 lua.c，静态编成一个 lua.exe（不用它 mingw 那一项的 lua55.dll）
lua_files=()
for f in lapi lcode lctype ldebug ldo ldump lfunc lgc llex lmem lobject lopcodes lparser lstate lstring ltable ltm lundump lvm lzio \
    lauxlib lbaselib lcorolib ldblib liolib lmathlib loadlib loslib lstrlib ltablib lutf8lib linit lua; do
    lua_files+=("$work/src/$lua/src/$f.c")
done
"$cc" -O2 -std=gnu99 -Wall -o "$work/bin/lua.exe" "${lua_files[@]}"
# SQLite：命令行（shell.c）加整个库（sqlite3.c）
"$cc" -O2 -o "$work/bin/sqlite3.exe" "$work/src/$sqlite/shell.c" "$work/src/$sqlite/sqlite3.c"
rm -rf "$work/lua-tests"
cp -R "$work/src/$lua_tests" "$work/lua-tests"
echo "编好了：$work/bin/lua.exe、$work/bin/sqlite3.exe"
