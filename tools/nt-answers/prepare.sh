#!/bin/bash
# SPDX-License-Identifier: MIT
# 备运行时（keainie-base --prepare，ADR 0320 第 10 条）半路被停掉、盘满了：不留半份，环境照样建得了，再备一回就好。不开窗口，一分钟。
# 用法：tools/nt-answers/prepare.sh <keainie-base> <运行时的文件夹> <工作文件夹>
set -uo pipefail
[ $# -eq 3 ] || { echo "用法：$0 <keainie-base> <运行时的文件夹> <工作文件夹>" >&2; exit 2; }
mkdir -p "$3" && work=$(cd "$3" && pwd -P)/prepare || exit 2
[ ! -e "$work" ] || { echo "$work 已经有了" >&2; exit 2; }
mkdir -p "$work"/{rt/bin,full} || exit 2
# 套接字的路径最长 104 个字节，临时夹要放在短的地方
tmp=$(mktemp -d /tmp/keainie-prepare.XXXXXX) || exit 2
disk=
finish() {
    [ -z "$disk" ] || hdiutil detach -quiet -force "$disk"
    rm -rf "${work:?}" "${tmp:?}"
}
trap finish EXIT
cp "$(dirname "$1")"/{keainie-base,libbase_host.dylib} "$work/rt/bin/" && cp -Rc "$2/lib" "$2/share" "$work/rt/" && rm -rf "$work/rt/share/keainie" || exit 2
base=$work/rt/bin/keainie-base ntdll=$work/rt/lib/wine/x86_64-windows/ntdll.dll ready=$work/rt/share/keainie
export KEAINIE_BASE_HEADLESS=1 TMPDIR=$tmp/
bad=0
check() { if [ "$2" = "$3" ]; then echo "对：$1"; else bad=1; echo "不对：$1（要 $2，是 $3）"; fi; }
left() { find "$ready/" "$tmp" -mindepth 1 -maxdepth 1 -name "registry.*" -o -name "keainie-base-prepare-*" 2>/dev/null | wc -l | tr -d ' '; }
# 新环境建不建得了：C 盘在、登记项在
makes() {
    mkdir -p "$work/$1/drive_c"
    KEAINIE_BASE_HOME=$work/$1 "$base" --ntdll-start "$ntdll" cmd /c "reg query HKLM\\Software\\Microsoft /ve >nul 2>nul & if exist C:\\windows\\system32\\cmd.exe echo ok" </dev/null 2>/dev/null | tr -d '\r'
}

# 头一回要等系统翻好那些 dll，先备一回，后面才快，停得到每一步
"$base" --prepare "$ntdll"; check "头一回就备得好" 0 $?
# 备好以后自己在后台把运行时的库都载入一遍（新地方的库头一回载入时 Rosetta 要翻，显卡那个近 10 秒）；翻完就走，再来一遍不到 2 秒
translating() { ps -axww -o command= | grep -xF -- "$base --translate $ntdll" >/dev/null; }
translating; check "备好以后在后台翻别的库" 0 $?
for _ in $(seq 300); do translating || break; sleep 0.2; done
translating; check "翻完自己走" 1 $?
SECONDS=0; "$base" --translate "$ntdll"; check "都翻过了，再来一遍马上完" 1 $((SECONDS < 3))
rm -f "$ready"/registry.*
# 从刚开始到快好了，在五个时刻强行停掉它和它开的
for at in 0.1 0.4 0.8 1.2 1.6; do
    set -m
    "$base" --prepare "$ntdll" >/dev/null 2>&1 &
    pid=$!
    set +m
    sleep $at
    kill -9 -- "-$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
    # 要么没备成，要么（到那时已经备完了）整份在
    if [ -e "$ready/registry.seed" ]; then check "$at 秒停掉：已经备完，单子也在" 1 "$([ -s "$ready/registry.folders" ] && echo 1)"; rm -f "$ready"/registry.*; fi
done
check "停过以后，环境照样建得了" ok "$(makes one)"
"$base" --prepare "$ntdll"; check "再备一回就好" 0 $?
"$base" --prepare "$ntdll"; check "备过了再备也说好" 0 $?
check "前几趟留下的都收了，只剩两份" 2 "$(left)"
check "备好的用得上" ok "$(makes two)"

# 盘满：放它的地方是一个小盘，填到只剩一点
disk=$work/full
hdiutil create -quiet -size 6m -fs HFS+ -volname keainie-full "$work/full.dmg" && hdiutil attach -quiet -nobrowse -mountpoint "$disk" "$work/full.dmg" || exit 2
rm -rf "${ready:?}" && ln -s "$disk" "$ready"
dd if=/dev/zero of="$disk/fill" bs=1k 2>/dev/null
"$base" --prepare "$ntdll" 2>"$work/err.txt"; done=$?
check "盘满了说没备成" 1 $((done != 0))
check "说了为什么" 1 "$(grep -c '没能运行' "$work/err.txt")"
check "盘上没留半份" fill "$(cd "$disk" && ls)"
check "盘满了没备成，环境照样建得了" ok "$(makes three)"
rm "$disk/fill"
"$base" --prepare "$ntdll"; check "腾出地方再备就好" 0 $?
check "两份都在" "registry.folders registry.seed" "$(cd "$disk" && echo registry.*)"
exit $bad
