#!/bin/bash
# SPDX-License-Identifier: MIT
# 跑真程序的题（ADR 0241），一行一题打「Real/题名<Tab>答案」，只打和机器无关的；真 Windows、Wine、底座照同一份比。
#
# 用法：tools/real-programs/run.sh <工作文件夹> [启动程序和它的参数…]
#   工作文件夹是 build.sh 编好的那个。后面不给就直接跑 .exe（真 Windows 上）；给了就用它启动，比如
#   `keainie-base --ntdll-start <ntdll.dll>`、`wine`。每道题有时间上限，超时答 timeout。
set -uo pipefail
if [ $# -lt 1 ]; then
    echo "用法：$0 <工作文件夹> [启动程序和它的参数…]" >&2
    exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
work=$(cd "$1" && pwd)
shift
launch=("$@")
lua=$work/bin/lua.exe
sqlite=$work/bin/sqlite3.exe

# 跑一个程序：上限几秒、标准输出去掉 \r；退出码放进 code 这个变量，超时是 124
run() {
    local limit=$1
    shift
    # 启动程序可以是空的：Mac 自带的 bash 3.2 在 set -u 下展开空数组要这样写
    timeout "$limit" ${launch[@]+"${launch[@]}"} "$@" > "$work/last-stdout.txt" 2> "$work/last-stderr.txt"
    code=$?
    out=$(tr -d '\r' < "$work/last-stdout.txt")
}

line() { printf 'Real/%s\t%s\n' "$1" "$2"; }

cd "$work" || exit 1
run 60 "$lua" -v
line lua_version "$out exit=$code"
run 60 "$lua" -e "print(string.format('%d %.3f %s', 7 * 6, math.pi, ('ab'):rep(3)))"
line lua_hello "$out exit=$code"

# 文件：写、追加、按行读、挪位置读、改名、删（C 运行库的文本模式，\n 写成 \r\n）；时间只问 1970 年那一刻的 UTC
cat > files.lua <<'EOF'
local name = "real-files.txt"
local f = assert(io.open(name, "w"))
f:write("one\n", "two\n", 3, "\n")
f:close()
f = assert(io.open(name, "a"))
f:write("four\n")
f:close()
local lines = {}
for l in io.lines(name) do lines[#lines + 1] = l end
f = assert(io.open(name, "rb"))
local size = f:seek("end")
f:seek("set", 5)
local second = f:read("l")
f:close()
assert(os.rename(name, name .. ".moved"))
local gone = io.open(name) == nil
assert(os.remove(name .. ".moved"))
print(table.concat(lines, ","), size, second, gone, io.open(name .. ".moved") == nil,
      os.date("!%Y-%m-%d %H:%M:%S", 0), os.getenv("KEAINIE_SURELY_NOT_SET") == nil)
EOF
run 60 "$lua" files.lua
line lua_files "$out exit=$code"

# Lua 的官方测试，一个文件一题（用户模式：跳过太慢的和不可移植的）：走完答 ok，没走完记下第一个出错的位置
# （「某个.lua:行号:」）。all.lua 一口气跑全部，有一个不对后面的就都没跑，所以不用它；它最后一个是 files.lua，
# 里面写 /dev/null，真 Windows 上没有这个文件夹，答案是停在那一行。
cd "$work/lua-tests" || exit 1
for t in main gc db calls strings literals tpack attrib gengc locals constructs code big cstack nextvar pm utf8 api memerr \
    events vararg closure coroutine goto errors math sort bitwise verybig files; do
    run 300 "$lua" -e "_U=true _soft=true _port=true _nomsg=true" "$t.lua"
    stop=$(tr -d '\r' < "$work/last-stderr.txt" | grep -o '[A-Za-z_]*\.lua:[0-9]*:' | head -1)
    if [ "$code" = 0 ]; then line "lua_test_$t" ok; else line "lua_test_$t" "exit=$code stop=${stop:-none}"; fi
done

# SQLite：新库，照 sqlite.sql 一步一步做，每行输出一题
rm -rf "$work/sqlite-run"
mkdir -p "$work/sqlite-run"
cp "$here/sqlite.sql" "$work/sqlite-run/"
cd "$work/sqlite-run" || exit 1
run 300 "$sqlite" -batch -bail test.db ".read sqlite.sql"
n=0
while IFS= read -r l; do
    n=$((n + 1))
    line "$(printf 'sqlite_%02d' "$n")" "$l"
done <<< "$out"
line sqlite_exit "$code"
