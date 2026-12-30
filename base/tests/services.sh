#!/bin/bash
# 在仓库根上跑。默认只测同进程。加 --process 再验服务、按需运行和登记触发。
set -eu
here=$PWD
b=$here/target-cx/x86_64-apple-darwin/debug
work=$(mktemp -d "$here/target-cx/services.XXXXXX")
trap 'rm -rf "$work"' EXIT
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$here/rt" TMPDIR="${KEAINIE_NIGHT_TMPDIR:-$work}"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
for unit in services-unit service-dependents; do
    python3 "base/tests/$unit.py" > "$work/$unit.c"
done
args=()
tests="services-unit service-dependents tasklocal taskrace"
if [ "${1-}" = --process ]; then tests="tasklocal svcconfig svcenum service"
else args=(local); fi
cd "$work"
for arch in x86_64 i686; do
    for test in $tests; do
        echo "$arch $test"
        src="$here/tools/nt-answers/$test.c"
        opts=()
        if [ "$test" = services-unit ] || [ "$test" = service-dependents ]; then
            src="$work/$test.c"
            opts=(-Werror -iquote "$here/wine/src" -iquote "$here/wine/src/include")
        fi
        if [ "$test" = tasklocal ]; then opts=(-municode -lole32 -loleaut32 -luuid); fi
        if [ "$test" = taskrace ]; then opts=(-Wextra -Werror -lole32 -loleaut32 -luuid); fi
        "$arch-w64-mingw32-gcc" -O1 -Wall -static "$src" -o "$test.exe" "${opts[@]}" -ladvapi32 -luser32
        export KEAINIE_HOME="$work/$arch-$test"
        mkdir "$KEAINIE_HOME"
        ./keainie-base --ntdll-start "$here/rt/lib/wine/x86_64-windows/ntdll.dll" "$work/$test.exe" "${args[@]}"
        if [ "${1-}" != --process ]; then rm -rf "$KEAINIE_HOME"; fi
    done
done
