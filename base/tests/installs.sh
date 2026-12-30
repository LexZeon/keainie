#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 仓库根上跑，先编 x86_64 的 base-host。只用本地 rt 和自己编的程序，不运行会取材料的 M10 总脚本。
set -euo pipefail
# --process 只在沙盒外跑，验 RunOnce。--quick 不跑较慢的回滚和修复组。
# --dual 只比安装范围。四组双用途选择另查修复和卸载，沿用第十五段的 HKLM、HKCU 答卷。
# --rmfiles 查文件和映像占用。--rm-pair 另起子进程，只在沙盒外跑。
# --environment 比环境变量的装、修、卸和两种取消。
# --registry 安装写值、卸载删值后另改，核对撤销和提交。
# --ini 安装器写好配置后再由用户原地改写，验取消和提交。
# --shortcuts 改快捷方式的参数、截短、占用和换件后取消或提交。
# --payload 普通文件复制和解包后原地改写，验撤销和提交。
# --target 换走已安装的普通文件和 ini，再取消或提交。
# --backup-content 在同一个文件号上改留底，另验未关闭的写句柄。
# --backup 在一次性 C 盘上换走安装器留底，验撤销和提交。
# --conditions 比第十二段和带 Transitive 的变体。
mode=${1:-all}
case "$mode" in all|--quick|--process|--keep|--dual|--conditions|--links|--rmfiles|--rm-pair|--environment|--backup|--backup-content|--registry|--ini|--payload|--shortcuts|--target) ;; *) exit 2 ;; esac
here=$PWD
b=$here/target-cx/x86_64-apple-darwin/debug
parts=$here/tools/milestones/install
work=$(mktemp -d "$here/target-cx/installs.XXXXXX")
trap 'rm -rf "$work"' EXIT
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$here/rt" TMPDIR="${KEAINIE_NIGHT_TMPDIR:-$work}"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
cd "$work"
run() {
    ./keainie-base --ntdll-start "$here/rt/lib/wine/x86_64-windows/ntdll.dll" "$work/$1.exe" "${@:2}"
}

# 微软 RmGetList。只比所需项数、完整表和进程身份，普通数据映射另收真机答案。
check_users() {
    local entry
    tr -d '\r' < result | tee listing
    for entry in $users; do
        grep -q "^$entry short=234 need=1 .*full=0 need=1 count=1 .*pid=1 start=1 " listing
    done
    for entry in $empty; do
        grep -q "^$entry short=0 need=0 .*full=0 need=0 count=0 " listing
    done
}

# 只取不需要外部程序、其他卷或链接的段落。照 M10，ini 两个键只比内容。
same_order() {
    tr -d '\r' | sed 's#Other=user//K=user//#K=user//Other=user//#'
}
sed -n '/^一、/,/^二、/{ /^二、/!p; }
        /^三、/,/^四、/{ /^四、/!p; }
        /^六、/,/^七、/{ /^七、/!p; }
        /^八、/,/^九、/{ /^九、/!p; }
        /^十、/,/^十一、/{ /^十一、/!p; }
        /^十四、换新版/,/^十三、/{ /^十三、/!p; }
        /^收拾/,$p' "$parts/keep.windows-2025.txt" | same_order > expected
sed -n '/^十五、.*原来没有$/,/^装到一半不成/{ /^装到一半不成/!p; }
        /^收拾/,$p' "$parts/keep.windows-2025.txt" | same_order > scopes
sed -n '/^十二、条件/,/^十四、/{ /^十四、/!p; }
        /^收拾/,$p' "$parts/keep.windows-2025.txt" | same_order > fixed
tail -2 expected > footer
# 微软 Component Table、REINSTALLMODE 和回滚规则推得的结果，单列，和原卷分开。
cat > conditions <<'EOF'
起初条件不成立
先不装：答 0
  a=「package 1」 b=没有 空=0 值=2「」
补装：答 0
  a=「package 1」 b=「package 1」 空=1 值=0「on」
卸：答 0
  a=没有 b=没有 空=0 值=2「」
起初条件成立
装：答 0
  a=「package 1」 b=「package 1」 空=1 值=0「on」
移除时取消：答 1602（取消过）
  a=「package 1」 b=「package 1」 空=1 值=0「on」
移除：答 0
  a=「package 1」 b=没有 空=0 值=2「」
仍不装：答 0
  a=「package 1」 b=「user b」 空=0 值=0「user」
卸：答 0
  a=没有 b=「user b」 空=0 值=0「user」
EOF
cat footer >> conditions
check_msi() {
    local answer=$1
    shift
    # 每段另起进程，上一段的产品不能留到下一段。原答卷只在末尾收拾一次。
    : > actual
    for part in "$@"; do
        echo "keep $part"
        run keep "$part" > raw
        same_order < raw > section
        tail -2 section | diff -u footer -
        head -n "$(( $(wc -l < section) - 2 ))" section >> actual
    done
    tail -2 section >> actual
    diff -u "$answer" actual
    echo "M10 $answer $(wc -l < actual | tr -d ' ') 行相同"
}

# 微软 Environment Table 和 M10 msi-silent 原卷。分开核对值的类型、原文和不存在三种情况。
check_environment() {
    local phase=$1
    run msienv --isolated "$phase" > raw
    tr -d '\r' < raw > actual
    if [ "$phase" = abort ]; then
        diff -u aborted actual
        echo "M10 environment abort $(wc -l < actual | tr -d ' ') 行相同"
        return
    fi
    {
        echo '装：答 0'
        sed 's/^/installed /' installed
        if [ "$phase" = cycle ]; then
            echo '修：答 0'
            sed 's/^/repaired /' installed
        else
            echo '半途卸：答 1602（取消过）'
            sed 's/^/cancelled /' installed
        fi
        echo '卸：答 0'
        if [ "$phase" = cycle ]; then
            sed 's/^/removed /' removed
        else
            sed 's/^Middle .*/Middle 1 [lib]/; s/^Changed .*/Changed -/; s/^/removed /' removed
        fi
    } > wanted
    diff -u wanted actual
    echo "M10 environment $phase $(wc -l < actual | tr -d ' ') 行相同"
}

cat > aborted <<'EOF_ABORTED'
半途装：答 1602，取消 1
aborted Keep 1 [user]
aborted New -
aborted Match 1 [old]
aborted Other 1 [new]
aborted Absent -
aborted Clear 1 [old]
aborted List 2 [%TEMP%;binary]
aborted Head 1 [binary;lib]
aborted First -
aborted Middle 1 [lib]
aborted Full -
aborted Changed -
aborted Machine -
aborted Stay 1 [old]
aborted Default -
EOF_ABORTED
cat > installed <<'EOF_INSTALLED'
Keep 1 [user]
New 1 [package]
Match -
Other 1 [new]
Absent -
Clear -
List 2 [%TEMP%;binary;bin]
Head 1 [bin;binary;lib]
First 1 [bin]
Middle 1 [lib;bin]
Full 1 [one;two]
Changed 1 [bin]
Machine 1 [C:\Program Files\捏捏留底\]
Stay 1 [package]
Default 1 [package]
EOF_INSTALLED
cat > removed <<'EOF_REMOVED'
Keep 1 [user]
New -
Match -
Other 1 [new]
Absent -
Clear -
List 2 [%TEMP%;binary]
Head 1 [binary;lib]
First -
Middle 1 [lib;tools]
Full -
Changed 1 [lib;bin;tools]
Machine -
Stay 1 [package]
Default -
EOF_REMOVED

# ADR 0321：在两次启动之间从 Mac 这一侧看旧版和新稿，再核对两次打开看到的内容。
resume() {
    local folder=$KEAINIE_HOME/base/drive_c/捏捏重启
    if [ "$mode" = --process ]; then run restart stage once; else run restart stage; fi
    [ "$(cat "$folder/held.txt")" = old ] && [ "$(cat "$folder/new.txt")" = new ] || return 1
    run restart mark 首开
    [ "$(cat "$folder/held.txt")" = new ] && [ ! -e "$folder/new.txt" ] || return 1
    run restart mark 再开
    if [ "$mode" = --process ]; then
        printf '%s：held.txt「new」\n' 续装 首开 再开 > want
    else
        printf '%s：held.txt「new」\n' 首开 再开 > want
    fi
    diff -u want "$folder/log.txt"
    cat "$folder/log.txt"
}

[ "$(wc -l < expected)" -eq 208 ] && [ "$(wc -l < scopes)" -eq 76 ] || exit 2
for arch in x86_64 i686; do
    echo "$arch"
    cc=$arch-w64-mingw32-gcc
    export KEAINIE_HOME="$work/$arch-home"
    if [ "$mode" = --registry ] || [ "$mode" = all ]; then
        "$cc" -O1 -static -DKEAINIE_REG_TEST "$here/tools/nt-answers/msireg.c" -o msireg.exe -lmsi -ladvapi32
        failed=0
        for phase in clean edit restore remove commit; do
            mkdir -p "$KEAINIE_HOME/base/drive_c/c041-isolated"
            run msireg --isolated "$phase" || failed=1
            rm -rf "$KEAINIE_HOME"
        done
        [ "$failed" = 0 ] || exit 1
        if [ "$mode" = --registry ]; then continue; fi
    fi
    if [ "$mode" = --ini ] || [ "$mode" = all ]; then
        "$cc" -O1 -static -DKEAINIE_INI_TEST "$here/tools/nt-answers/msiini.c" -o ini.exe -lmsi -ladvapi32
        failed=0
        for phase in unchanged reader equal empty tail busy between commit; do
            mkdir -p "$KEAINIE_HOME/base/drive_c/c039-isolated"
            run ini --isolated "$phase" || failed=1
            rm -rf "$KEAINIE_HOME"
        done
        [ "$failed" = 0 ] || exit 1
        if [ "$mode" = --ini ]; then continue; fi
    fi
    if [ "$mode" = --shortcuts ] || [ "$mode" = all ]; then
        "$cc" -O1 -static -DKEAINIE_LINK_TEST "$here/tools/nt-answers/msilink.c" -o shortcut.exe -lmsi -ladvapi32 -lole32 -luuid
        failed=0
        for phase in unchanged reader equal empty busy swap commit locked disabled; do
            mkdir -p "$KEAINIE_HOME/base/drive_c/c055-isolated"
            run shortcut --isolated "$phase" || failed=1
            rm -rf "$KEAINIE_HOME"
        done
        [ "$failed" = 0 ] || exit 1
        if [ "$mode" = --shortcuts ]; then continue; fi
    fi
    if [ "$mode" = --payload ] || [ "$mode" = all ]; then
        "$cc" -O1 -static -DKEAINIE_PAYLOAD_TEST "$here/tools/nt-answers/msipayload.c" -o payload.exe -lmsi -ladvapi32 -lcabinet -lole32
        failed=0
        for form in loose cab; do
            for phase in unchanged zero equal tail empty busy denied readonly commit; do
                mkdir -p "$KEAINIE_HOME/base/drive_c/c052-isolated"
                run payload --isolated "$form" "$phase" || failed=1
                rm -rf "$KEAINIE_HOME"
            done
        done
        [ "$failed" = 0 ] || exit 1
        if [ "$mode" = --payload ]; then continue; fi
    fi
    if [ "$mode" = --target ] || [ "$mode" = all ]; then
        "$cc" -O1 -static -DKEAINIE_TARGET_TEST "$here/tools/nt-answers/msitarget.c" -o target.exe -lmsi -ladvapi32
        failed=0
        for phase in links plain missing commit; do
            mkdir -p "$KEAINIE_HOME/base/drive_c/c035-isolated"
            run target --isolated "$phase" || failed=1
            rm -rf "$KEAINIE_HOME"
        done
        [ "$failed" = 0 ] || exit 1
        if [ "$mode" = --target ]; then continue; fi
    fi
    if [ "$mode" = --backup-content ] || [ "$mode" = all ]; then
        "$cc" -O1 -static "$here/base/tests/msi-backup-content.c" -o content.exe -lmsi -ladvapi32
        failed=0
        for phase in unchanged equal empty tail held held-commit commit zero reader; do
            mkdir -p "$KEAINIE_HOME/base/drive_c/c046-isolated"
            run content "$phase" || failed=1
            rm -rf "$KEAINIE_HOME"
        done
        [ "$failed" = 0 ] || exit 1
        if [ "$mode" = --backup-content ]; then continue; fi
    fi
    if [ "$mode" = --backup ] || [ "$mode" = all ]; then
        "$cc" -O1 -static "$here/base/tests/msi-backup.c" -o backup.exe -lmsi -ladvapi32
        failed=0
        for phase in cancel commit missing; do
            mkdir -p "$KEAINIE_HOME/base/drive_c/c032-isolated"
            run backup "$phase" || failed=1
            rm -rf "$KEAINIE_HOME"
        done
        [ "$failed" = 0 ] || exit 1
        if [ "$mode" = --backup ]; then continue; fi
    fi
    mkdir "$KEAINIE_HOME"
    if [ "$mode" = all ] || [ "$mode" = --environment ]; then
        "$cc" -O1 -static "$here/tools/nt-answers/msienv.c" -o msienv.exe -lmsi -ladvapi32
        check_environment abort
        check_environment cycle
        check_environment cancel
        if [ "$mode" = --environment ]; then
            rm -rf "$KEAINIE_HOME"
            continue
        fi
    fi
    # 微软 RmGetList、RM_UNIQUE_PROCESS。这里核对底座回归，真机差异另收 rmfiles 原卷。
    if [ "$mode" = all ] || [ "$mode" = --rmfiles ] || [ "$mode" = --rm-pair ]; then
        "$cc" -O1 -Wall -Wextra -Werror -static -DKEAINIE_RM_TEST "$here/tools/nt-answers/rmfiles.c" -o rmfiles.exe -lrstrtmgr
        users="open alias explicit combined duplicate"
        empty="closed isolated released wrongtime other"
        if [ "$mode" = --rm-pair ]; then
            run rmfiles pair > result
            users="$users child"
            empty="$empty gone"
        else
            run rmfiles > result
        fi
        check_users
        grep -qx 'sessions separate=1 keys=1' listing
        grep -q '^directory short=5 .*full=5 ' listing
        grep -q '^ended short=6 .*full=6 ' listing
        "$cc" -shared -O1 -Wall -Wextra -Werror -static "$here/tools/nt-answers/rmimage.c" -o rmimage.dll
        users="direct loaded retained both image-section image-view executable"
        empty="before direct-gone unloaded image-gone data-gone"
        if [ "$mode" = --rm-pair ]; then
            run rmfiles image-pair > result
            users="$users loaded-child"
            empty="$empty unloaded-child"
        else
            run rmfiles images > result
        fi
        check_users
        if [ "$mode" != all ]; then
            rm -rf "$KEAINIE_HOME"
            continue
        fi
    fi
    # 微软 IPropertyStore 和 IPersistFile。旧的 com 题只打印观察值，另用读回和重开题判成败。
    if [ "$mode" = all ] || [ "$mode" = --links ]; then
        "$cc" -O1 -Wall -Wextra -Werror -static "$here/tools/nt-answers/linkprops.c" -o linkprops.exe -lole32 -luuid
        run linkprops
        if [ "$mode" = --links ]; then
            rm -rf "$KEAINIE_HOME"
            continue
        fi
    fi
    if [ "$mode" != --keep ] && [ "$mode" != --dual ] && [ "$mode" != --conditions ]; then
        "$cc" -O1 -static -municode "$parts/restart.c" -o restart.exe -ladvapi32 -luser32
        resume
        if [ "$mode" != --process ]; then
            "$cc" -O1 -Wall -Werror -static "$here/tools/nt-answers/installcom.c" -o com.exe -lole32 -loleaut32 -luuid
            run com
        fi
    fi
    if [ "$mode" != --process ]; then
        "$cc" -O1 -static "$parts/keep.c" -o keep.exe -lmsi -ladvapi32
        if [ "$mode" = all ] || [ "$mode" = --keep ]; then check_msi expected 1 3 6 8 10 14
            # 同一个进程里先失败一回，接着换新版换到一半取消：退不干净的话，后一回会以为早就装好了
            run keep 2 3 > raw
            grep -q '^装第一版：答 0' raw && sed -n '/^三、/,$p' raw | sed '/^收拾/,$d' | same_order > after-failure
            sed -n '/^三、/,/^四、/p' expected | sed '/^四、/d;/^六、/,$d' | diff -u - after-failure
            echo "M10 失败以后接着装 $(wc -l < after-failure | tr -d ' ') 行相同"
            # 用户的 ini 是链接：值写进它指着的那份，链接还在；不成的时候那份原样
            for x in 成 不成; do
                mkdir -p "linked/$x" "linked/${x}的"
                rm -f "linked/$x/solo.ini"
                ln -s "../${x}的/solo.ini" "linked/$x/solo.ini"
            done
            run keep "links=Z:$(printf '%s' "$work/linked" | tr / '\\')" 18 | tr -d '\r' | sed '/^收拾/,$d' > linked-ini
            same_order < linked-ini > linked-ours
            sed -n '/^十八、/,/^十九、/{ /^十九、/!p; }' "$parts/keep.windows-2025.txt" | same_order | diff -u - linked-ours
            echo "M10 用户的 ini 是链接 $(wc -l < linked-ini | tr -d ' ') 行相同"
        fi
        if [ "$mode" = all ] || [ "$mode" = --conditions ]; then
            check_msi fixed fixed-off fixed-on
            check_msi conditions transitive-off transitive-on
        fi
        if [ "$mode" != --keep ] && [ "$mode" != --conditions ]; then
            check_msi scopes scopes
            if [ "$mode" = all ] || [ "$mode" = --dual ]; then
                for choice in dual dual-user dual-command dual-fixed; do check_msi scopes "$choice"; done
            fi
        fi
    fi
    rm -rf "$KEAINIE_HOME"
done
