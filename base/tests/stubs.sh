#!/bin/bash
# SPDX-License-Identifier: MIT
# 在仓库根运行。预期输出只适用于空白底座，真 Windows 的实测卷另存。
set -eu
here=$PWD
b=$here/target-cx/x86_64-apple-darwin/debug
work=$(mktemp -d "$here/target-cx/stubs.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$here/rt"
export KEAINIE_BASE_LANG=en-US TMPDIR="$work"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH

check() {
    local name=$1
    shift
    echo "$arch $name"
    "$arch-w64-mingw32-gcc" -Wall -Werror -O1 -static -o "$work/test.exe" "tools/nt-answers/$name.c" "$@"
    KEAINIE_HOME=$(mktemp -d "$work/home.XXXXXXXX")
    export KEAINIE_HOME
    if ! (cd "$KEAINIE_HOME" && TMPDIR="$KEAINIE_HOME" timeout --foreground 40 "$work/keainie-base" \
        --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/test.exe") \
        > "$work/out" 2> "$work/err"; then
        cat "$work/err" "$work/out" >&2
        exit 1
    fi
    rm -rf "$KEAINIE_HOME"
    tr -d '\r' < "$work/out" >> "$work/results"
}

for arch in x86_64 i686; do
    : > "$work/results"
    check stubcpu
    check stubquota -lntdll
    check stubfile -lntdll
    check stubstream
    check stubzone
    check stuborient -luser32
    check stubpointer -luser32
    check stubshell -lshell32 -lshlwapi -lole32 -luuid -ladvapi32 -luser32
    check windowprops -DWINDOWPROPS_FIXTURE -lshell32 -lole32 -luuid -luser32
    check stubstock -lshell32 -luser32 -lgdi32
    check stubassoc -DSTUBASSOC_FIXTURE -lshlwapi -lole32 -ladvapi32
    check stubicon -DSTUBICON_FIXTURE -lole32 -lgdi32 -ladvapi32
    check stubdev -DSTUBDEV_FIXTURE -lsetupapi -lcfgmgr32
    check stubtree -DSTUBTREE_FIXTURE -lsetupapi -lcfgmgr32
    check stubprofile -lpowrprof -ladvapi32
    check stubsession -lwtsapi32
    check stubretired -lnetapi32
    check stublocal -DSTUBLOCAL_FIXTURE -lnetapi32
    check stubip -liphlpapi
    check stubpackage -ladvapi32
    check stubrestart
    check stuburl -lshlwapi
    check stubclasses -DSTUBCLASS_FIXTURE -lsetupapi -lcfgmgr32 -ladvapi32
    check stubresources -DSTUBRES_FIXTURE -lcfgmgr32
    check stubreflection -DSTUBREFLECT_FIXTURE -ladvapi32
    diff -u base/tests/stubs.expected "$work/results"
    awk -v arch="$arch" 'END {print arch, NR, "行相符"}' "$work/results"
done
