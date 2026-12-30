#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 事先编好的系统库答得和现编的一字不差：base/mono/check.sh <底座运行时> <Mono 的夹> <precompile.sh 出的夹>
# check.cs 现编一遍、用事先编好的一遍，两种位数各比一次；再开一个窗体。
set -euo pipefail
runtime=${1:?底座运行时} mono=${2:?Mono 的夹} cache=${3:?事先编好的}
here=$(cd "$(dirname "$0")" && pwd)
runtime=$(cd "$runtime" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/mono-check.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
# APFS 上克隆不占地方
clone() { cp -Rc "$1" "$2" 2> /dev/null || cp -R "$1" "$2"; chmod -R u+w "$2"; }
# 两份运行时：只差有没有事先编好的。各用各的家，换运行时不重登记
for kind in without with; do
    share=$work/$kind/share/wine/mono
    clone "$runtime" "$work/$kind"
    rm -rf "${share:?}"
    mkdir -p "$share"
    clone "$mono" "$share/wine-mono-10.4.1"
    rm -rf "${share:?}/wine-mono-10.4.1/lib/mono/aot-cache"
done
cp -R "$cache" "$work/with/share/wine/mono/wine-mono-10.4.1/lib/mono/aot-cache"

run() {
    local kind=$1
    shift
    (cd "$work" && KEAINIE_HOME="$work/home-$kind" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT="$work/$kind" \
        "${KEAINIE_BASE_BIN:-$work/$kind/bin/keainie-base}" \
        --ntdll-start "$work/$kind/lib/wine/x86_64-windows/ntdll.dll" "$@" < /dev/null 2> "$work/err" | tr -d '\r')
}
cp "$here"/*.cs "$work/"
csc=$work/without/share/wine/mono/wine-mono-10.4.1/lib/mono/4.5/csc.exe
failed=0
for bits in x64 x86; do
    for name in check form; do
        run without "$csc" /nologo "/platform:$bits" "/out:$name-$bits.exe" \
            /r:System.Numerics.dll /r:System.Xml.Linq.dll /r:System.Drawing.dll /r:System.Windows.Forms.dll "$name.cs" > "$work/csc" || true
        [ -f "$work/$name-$bits.exe" ] || { echo "$name $bits 没编出来：" >&2; tail -5 "$work/csc" "$work/err" >&2; exit 1; }
        for kind in without with; do run "$kind" "$name-$bits.exe" > "$work/$name-$bits.$kind" || true; done
        count=$(wc -l < "$work/$name-$bits.without")
        [ "$count" -gt 0 ] || { echo "$name $bits 什么也没答：" >&2; tail -5 "$work/err" >&2; exit 1; }
        if diff "$work/$name-$bits.without" "$work/$name-$bits.with"; then
            echo "$name $bits $((count)) 行一样"
        else
            failed=1
        fi
    done
done
# 真用上了：装着事先编好的那一份（不是核对不上、悄悄退回现编）
cat > "$work/used.cs" << 'END'
using System; using System.Diagnostics; using System.Linq;
class Used { static void Main() { foreach (ProcessModule m in Process.GetCurrentProcess().Modules) if (m.ModuleName.EndsWith(".dll.dll", StringComparison.OrdinalIgnoreCase)) Console.WriteLine(m.ModuleName.ToLowerInvariant()); } }
END
run without "$csc" /nologo /out:used.exe used.cs > /dev/null
run with used.exe > "$work/used" || true
grep -q '^mscorlib.dll.dll$' "$work/used" || { echo "没用上事先编好的：$(cat "$work/used")" >&2; failed=1; }
exit "$failed"
