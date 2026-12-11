#!/bin/sh
# 对运行时里所有 Windows 程序和库跑 keainie inspect（B50a 的真实文件检查，顾问建议）：
# 全部要能解析；arch 要和所在的目录一致（x86_64-windows 里是 x86_64，i386-windows 里是 i386）；.dll 要标成 DLL，.exe 不要。
# 用法：inspect-runtime.sh <keainie> <运行时目录（里面有 lib/wine）>
set -u
k=$1
rt=$2
bad=0
total=0
for arch in x86_64 i386; do
    dir=$(find "$rt" -type d -path "*/lib/wine/$arch-windows" | head -1)
    if [ -z "$dir" ]; then
        echo "bad  找不到 lib/wine/$arch-windows"
        bad=$((bad + 1))
        continue
    fi
    for f in "$dir"/*.exe "$dir"/*.dll; do
        [ -f "$f" ] || continue
        total=$((total + 1))
        out=$("$k" inspect "$f" --json 2>&1)
        # ntoskrnl.exe 是内核映像，文件头里本来就标着 DLL
        case "$f" in *.dll | */ntoskrnl.exe) want_dll=true ;; *) want_dll=false ;; esac
        if ! printf '%s' "$out" | grep -q "\"arch\": \"$arch\"" ||
            ! printf '%s' "$out" | grep -q "\"dll\": $want_dll"; then
            echo "bad  $f"
            printf '%s\n' "$out" | head -5
            bad=$((bad + 1))
        fi
    done
done
echo "inspect：$total 个文件，$bad 个不对"
[ "$bad" -eq 0 ] && [ "$total" -gt 0 ]
