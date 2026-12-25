#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M1「命令行工具在底座上能用、够快」的验收（手册「总纲 v5」里程碑表）：三条一次量完，过了答 0。
#
#   tools/milestones/M1.sh <keainie-base> <ntdll.dll> <7-Zip 的文件夹> <Python 的文件夹> [默认运行时的秒数文件]
#
# 7-Zip 的文件夹：app/7z.exe（Windows 版）、mac/7zz（Mac 原生版，比逐字节用）、w/out.7z（要解的包，里面有中文名）。
# Python 的文件夹：Python314/python.exe（官方 embeddable 包）、t/bench.py（循环、JSON、sha256、读写中文名文件）。
# 默认运行时的秒数（可以不给）：两行「7z-a 秒数」「py 秒数」，用 `keainie run` 手量的（量法在手册的比快记分牌），
# 给了就比「不慢于默认运行时」，没给用记分牌上的 2.06、0.91。两边都比墙上时间（从敲命令到退出，用户等的就是这个）。
# 不碰用户的环境：解出来、压出来的东西都放在 7-Zip 文件夹的 w/ 下面，跑完删掉。
set -u
# 截图里的字按英语核对：底座的界面语言平时跟着 Mac 走
export KEAINIE_BASE_LANG=${KEAINIE_BASE_LANG:-en-US}
base=$1 ntdll=$2 z=$3 py=$4 default=${5:-}
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
if [ -z "${KEAINIE_HOME:-}" ]; then
    KEAINIE_HOME=$(mktemp -d) || exit 1
    export KEAINIE_HOME
    trap 'rm -rf "${KEAINIE_HOME:?}"' EXIT
fi
here=$(cd "$(dirname "$0")/../.." && pwd)
fail=0
say() { printf '%s\n' "$*"; }
ok() { say "  过  $*"; }
bad() { say "  没过 $*"; fail=1; }
run_base() { "$base" --ntdll-start "$ntdll" "$@"; }
seconds() { # 跑一遍，打印用了几秒（墙上时间）；跑不成功答 999
    python3 -I -c 'import subprocess, sys, time
t = time.perf_counter()
ok = subprocess.run(sys.argv[1:], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0
print(f"{time.perf_counter() - t:.2f}" if ok else "999")' "$@"
}
best() { # 两遍取快的（第一遍可能文件还没进缓存）
    local a b
    a=$(seconds "$@"); b=$(seconds "$@")
    python3 -I -c "print(min($a, $b))"
}
le() { python3 -I -c "import sys; sys.exit(0 if $1 <= $2 else 1)"; }
default_7z=2.06 default_py=0.91
if [ -n "$default" ]; then
    default_7z=$(awk '$1=="7z-a"{print $2}' "$default"); default_py=$(awk '$1=="py"{print $2}' "$default")
fi

say "① 7-Zip：解压 1.5 秒以内、逐字节和原生一样；压缩不慢于默认运行时（$default_7z 秒）"
cd "$z/w" || exit 2
rm -rf m1-base m1-mac m1.7z
# 每遍解到空文件夹（解到已有的文件里是覆盖，慢，两遍就不一样了），三遍取快的
t=999
for _ in 1 2 3; do
    rm -rf m1-base
    t=$(python3 -I -c "print(min($t, $(seconds "$base" --ntdll-start "$ntdll" "$z/app/7z.exe" x out.7z -om1-base -y)))")
done
"$z/mac/7zz" x out.7z -om1-mac -y >/dev/null
if le "$t" 1.5; then ok "解压 $t 秒"; else bad "解压 $t 秒"; fi
if diff -r m1-base m1-mac >/dev/null; then ok "解出来的 $(find m1-base -type f | wc -l | tr -d ' ') 个文件和原生一样"; else bad "解出来的和原生不一样"; fi
if find m1-base | grep -q '[^ -~]'; then ok "有中文名的文件"; else bad "包里没有中文名，换个包"; fi
t=$(seconds "$base" --ntdll-start "$ntdll" "$z/app/7z.exe" a -mx1 m1.7z m1-base)
if le "$t" "$default_7z"; then ok "压缩 $t 秒"; else bad "压缩 $t 秒"; fi
if "$z/mac/7zz" t m1.7z >/dev/null; then ok "压出来的包原生 7zz 校验过"; else bad "压出来的包原生 7zz 校验不过"; fi
rm -rf m1-base m1-mac m1.7z

say "② Python：脚本不慢于默认运行时（$default_py 秒），终端里中文读写对、启动没有报错的提示"
cd "$py" || exit 2
t=$(best "$base" --ntdll-start "$ntdll" Python314/python.exe t/bench.py)
if le "$t" "$default_py"; then ok "脚本 $t 秒"; else bad "脚本 $t 秒"; fi
# 等程序起来再打字（打字时程序还没起来，终端那时的设置不归程序管）；打完关掉，等于按 ^D
out=$( (sleep 1; printf '可爱捏\n'; sleep 1) | script -q /dev/null "$base" --ntdll-start "$ntdll" Python314/python.exe -c "s=input(); print('读到', s, len(s))" 2>&1 | tr -d '\r')
if printf '%s' "$out" | grep -q '读到 可爱捏 3'; then ok "终端里读写中文"; else bad "终端里读写中文：$out"; fi
if printf '%s' "$out" | grep -qi 'could not\|error\|找不到'; then bad "启动有提示：$out"; else ok "启动没有提示"; fi
pt=$(run_base Python314/python.exe -c "import time; [i*i for i in range(10**6)]; print(time.process_time() > 0)" 2>&1 | tr -d '\r')
if [ "$pt" = True ]; then ok "time.process_time() 有数"; else bad "time.process_time()：$pt"; fi

say "③ 这两个程序没做的调用清零（missing.py）"
lists=$(mktemp -d) || exit 1
list=$lists/m1.tsv
printf '7z-a\t%s\t30\t../app/7z.exe a -mx1 m1.7z ../app\n7z-x\t%s\t30\t../app/7z.exe x out.7z -om1 -y\nPython\t%s\t30\tPython314/python.exe t/bench.py\n' "$z/w" "$z/w" "$py" > "$list"
missing=$(python3 -I "$here/tools/base-round/missing.py" "$base" "$ntdll" "$list" "$(dirname "$list")/logs" 2>&1)
rm -rf "$z/w/m1.7z" "$z/w/m1"
if printf '%s\n' "$missing" | grep -E '^(7z|Python)' | grep -qv '没做的 0 个'; then
    bad "还有没做的调用："; printf '%s\n' "$missing" | grep -E '^(7z|Python)'
else ok "没做的调用 0 个"; fi

if [ $fail = 0 ]; then say "M1 验收过了"; else say "M1 验收没过"; fi
exit $fail
