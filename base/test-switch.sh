#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0320、0322、0357。只对两个解开的包读文件。在新家里交替打开同一个 C 盘，不碰现有环境。
set -euo pipefail
old=$(cd "${1:?旧包目录}" && pwd -P)
new=$(cd "${2:?新包目录}" && pwd -P)
work=$(mktemp -d "${TMPDIR:-/tmp}/switch.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME=$work/home KEAINIE_BASE_HOME=$work/home/base KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_TRASH_TEST=$work/trash KEAINIE_BASE_VERBOSE=1
mkdir -p "$KEAINIE_BASE_HOME/drive_c" "$KEAINIE_BASE_TRASH_TEST"
# 用 Win32 文件和注册表接口各留一份。两种位数交替读写，前一版写的后一版必须读得到。
cat > "$work/save.c" <<'C'
#include <windows.h>
#include <stdio.h>
int main(int argc, char **argv) {
    HKEY key;
    DWORD value = 0, size = sizeof(value), type = 0;
    if (argc != 2) return 1;
    DWORD step = (DWORD)(argv[1][0] - '0');
    if (RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\ReleaseTest", 0, NULL, 0,
                        KEY_READ | KEY_WRITE, NULL, &key, NULL)) return 2;
    if (step) {
        FILE *in = fopen("C:\\save.dat", "rb");
        if (!in || fgetc(in) != (int)step || fclose(in)) return 3;
        if (RegQueryValueExW(key, L"step", NULL, &type, (BYTE *)&value, &size)
            || type != REG_DWORD || size != sizeof(value) || value != step) return 4;
    }
    value = step + 1;
    if (RegSetValueExW(key, L"step", 0, REG_DWORD, (BYTE *)&value, sizeof(value)) || RegCloseKey(key)) return 5;
    FILE *out = fopen("C:\\save.dat", "wb");
    if (!out || fputc((int)value, out) == EOF || fclose(out)) return 6;
    printf("%u %lu\n", (unsigned)(8 * sizeof(void *)), value);
    return 0;
}
C
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -Wall -Werror -o "$work/$arch.exe" "$work/save.c" -ladvapi32
done
run_one() {
    local runtime=$1 arch=$2 step=$3 bits=64
    if [ "$arch" = i686 ]; then bits=32; fi
    "$runtime/bin/keainie-base" --ntdll-start "$runtime/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe" "$step" \
        > "$work/out" 2> "$work/log" || { tail -40 "$work/log" >&2; return 1; }
    test "$(tr -d '\r' < "$work/out")" = "$bits $((step+1))"
    if [ "$runtime" = "$new" ]; then
        grep -q '用拼包时登记的种子' "$work/log" || { echo '没用上随包种子' >&2; tail -20 "$work/log" >&2; return 1; }
    fi
    echo "$(basename "$runtime") $bits 位：存档和登记项 $step → $((step+1))"
}
run_one "$old" x86_64 0
run_one "$new" i686 1
run_one "$old" x86_64 2
# 模拟上次准备中断，环境中只留下残缺的缓存。用户的 hive 和存档不动。
printf 'half' > "$KEAINIE_BASE_HOME/runtime-registry.seed"
run_one "$new" x86_64 3
run_one "$old" i686 4
