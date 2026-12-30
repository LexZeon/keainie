#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 在根目录跑，传入备齐 .so 和 dylib 的底座程序及运行时。见 docs/research/move-copy.md。
set -eu
base=${1:?底座的程序，绝对路径}
export KEAINIE_BASE_RT=${2:?运行时，绝对路径}
work=$(mktemp -d "$PWD/target-cx/move-copy.XXXXXXXX")
trap 'rm -r "${work:?}"' EXIT
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export TMPDIR="$work" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_BASE_TRASH_TEST"
python3 base/tests/move-copy.py > "$work/unit.c"
run_guest() {
    (cd "$KEAINIE_HOME" && timeout --foreground 40 "$base" --ntdll-start \
        "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@")
}
for a in x86_64 i686; do
    echo "$a"
    export KEAINIE_HOME="$work/$a"
    mkdir "$KEAINIE_HOME"
    "$a-w64-mingw32-gcc" -O1 -Wall -Werror -static -Iwine/src/include "$work/unit.c" -o "$work/$a.exe" -lntdll
    run_guest "$work/$a.exe"
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static -municode \
        tools/nt-answers/two-files/move-copy.c -o "$work/local-$a.exe"
    run_guest "$work/local-$a.exe" --local > "$work/actual"
    cat "$work/actual"
    # 真机的错误码待答。底座回归只要求原件完好、复制到自己报错、覆盖别的文件成功。
    grep -Eq '^self ok=0 .* src=full dst=- ' "$work/actual"
    grep -Eq '^alias ok=0 .* src=full dst=full ' "$work/actual"
    grep -Eq '^overwrite ok=1 .* src=full dst=full ' "$work/actual"
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static -DKEAINIE_TEST \
        tools/nt-answers/two-files/copy-target.c -o "$work/target-$a.exe"
    run_guest "$work/target-$a.exe" > "$work/targets"
    cat "$work/targets"
    # 微软 CopyFileExW、CreateHardLinkW。真机错误优先级和属性继承另问。
    grep -q '^shorter ok=1 .* src=new dst=new ' "$work/targets"
    grep -q '^empty ok=1 .* src=empty dst=empty ' "$work/targets"
    for mode in alias hidden-alias; do
        grep -q "^$mode ok=0 .* src=new dst=new " "$work/targets"
    done
    for mode in hidden readonly; do
        grep -q "^$mode ok=0 err=5 src=new dst=old " "$work/targets"
    done
    for mode in no-write exclusive; do
        grep -q "^$mode ok=0 .* src=new dst=old " "$work/targets"
    done
    grep -q '^other-name ok=1 .* src=new dst=new other=new ' "$work/targets"
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static -DKEAINIE_TEST \
        tools/nt-answers/two-files/copy-progress.c -o "$work/progress-$a.exe"
    run_guest "$work/progress-$a.exe"
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static -DKEAINIE_TEST \
        tools/nt-answers/two-files/copy2.c -o "$work/copy2-$a.exe"
    run_guest "$work/copy2-$a.exe"
    rm -r "${KEAINIE_HOME:?}"
done

# 实库的字节锁和只读链接，另用临时 DLL 模拟跨卷和换稿。
python3 base/tests/move-copy-locks.py "$base" "$KEAINIE_BASE_RT"
