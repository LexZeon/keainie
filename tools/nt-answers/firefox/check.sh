#!/bin/bash
# SPDX-License-Identifier: MIT
# 让火狐开出窗口时出的题：编好、在底座上跑，和真 Windows Server 2025 的答案（*.windows.txt，拿 tools/ask-windows/ask.sh 问的）一行行比。
#   check.sh <keainie-base> <运行时的 ntdll.dll> [题名…]
# 题：thr 新线程的 TLS 指针和小栈；stk 64 KB 的栈、各种提交大小，用完了收到什么；leaf 自己生成的代码里出错；nccalc 自己画标题栏的窗口；xmem、xpart 对别的进程的内存做事；
# xwin 别的进程的窗口；xsta 窗口站和桌面、desksd 它们的描述符（连同窗口过程就是 DefWindowProc 的窗口的标题）；tzq 只有答案（它要改时区，底座上由 base_nt::zone 的单元测试照着对）。
# xcommit 几个进程映射同一块先预留的内存，谁提交的别的都看得到；order 进程开头加载 dll 的次序和走哪个入口（要带 base/wine-patches/0008 的 ntdll.dll）。
# parent 谁开的子进程、从进程号找到父进程的 exe；devpath 不从 \??\ 写起的 NT 路径（设备路径这些）；imgbase 映像在每个进程里放在同一个地址；
# idle 等别的程序头一回闲下来（WaitForInputIdle），要跑二十来秒；selfidle 控制台程序拿它问自己。
# mitig 问、设进程的减灾（要带 base/wine-patches/0009 的 kernelbase.dll，和 ntdll.dll 放在一起）。
# dwface 几条线程一起建、放 DirectWrite 的字体（要带 base/wine-patches/0010 的 dwrite.so，不带的一半会崩）。
# xctl 给别的进程的编辑框、列表框、组合框发消息，哪些系统消息带着指针过去，问别的进程的线程的焦点；watchtime 盯文件夹时只要建立时间、只要看过的时间。
# 还没做到一样的写在 not-yet.txt，跳过。
set -u
base=${1:?底座在哪} ntdll=${2:?ntdll.dll 在哪}; shift 2
here=$(cd "$(dirname "$0")" && pwd); work=$(mktemp -d) || exit 1; trap 'rm -rf "${work:?}"' EXIT
# 底座的家（C 盘、登记项）用自己的，不写进默认的 ~/.keainie/base；外面给了 KEAINIE_HOME 就用外面的
export KEAINIE_HOME=${KEAINIE_HOME:-$work/home}
libs() { case $1 in nccalc | xwin) echo -lgdi32 -luser32 ;; idle | selfidle | xctl) echo -luser32 ;; dwface) echo -ldwrite ;; xsta | desksd) echo -luser32 -ladvapi32 ;; devpath | parent) echo -lntdll ;; order) echo -luser32 -lntdll -fno-stack-protector ;; imgbase) echo -lntdll -Wl,--dynamicbase,--high-entropy-va ;; stk) echo -Xlinker --stack -Xlinker 0x10000,0x1000 ;; esac; }
[ $# -gt 0 ] || set -- thr stk leaf nccalc xmem xpart xwin xsta desksd xcommit order parent devpath imgbase idle selfidle mitig dwface watchtime xctl
bad=0
for name; do
    # shellcheck disable=SC2046
    x86_64-w64-mingw32-gcc -O2 -o "$work/$name.exe" "$here/$name.c" $(libs "$name") || exit 2
    KEAINIE_BASE_HEADLESS=1 "$base" --ntdll-start "$ntdll" "$work/$name.exe" 2>"$work/$name.err" | tr -d '\r' | grep '^答 ' >"$work/$name.txt"
    for side in "$here/$name.windows.txt" "$work/$name.txt"; do
        awk 'NR == FNR { if ($1 !~ /^#/) skip[$1] = 1; next } !($2 in skip)' "$here/not-yet.txt" "$side" >"$work/$(basename "$side").same"
    done
    if diff "$work/$name.windows.txt.same" "$work/$name.txt.same"; then
        echo "${name}：$(wc -l <"$work/$name.txt.same" | tr -d ' ') 行都一样，跳过还没做的 $(($(wc -l <"$here/$name.windows.txt") - $(wc -l <"$work/$name.windows.txt.same"))) 行"
    else
        bad=1; tail -5 "$work/$name.err"
    fi
done
exit $bad
