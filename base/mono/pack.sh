#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 拼 Mono 附件：base/mono/pack.sh <底座运行时> <官方 wine-mono-10.4.1-x86.tar.xz> <编译器夹> <放哪>
#   编译器夹：.github/workflows/mono.yml 编的 libmono-2.0-{x86_64,x86}.dll，和 System.Drawing 的源码（drawing/）
# 出 <放哪>/wine-mono-10.4.1-keainie2.tar.xz 和 .sha256。和官方原件差三处：两份 libmono、System.Drawing 换成打了
# patches/mono 补丁的，多一个 lib/mono/aot-cache（事先编好的系统库和一份说明）。别的文件原样。
set -euo pipefail
runtime=${1:?底座运行时} official=${2:?官方附件} compiler=${3:?编译器夹} out=${4:?放哪}
here=$(cd "$(dirname "$0")" && pwd)
# 和 crates/keainie-wine/src/addons.rs 登记的是同一份
echo "a16606ef0724202e6a6848ece6e0cbba64d11e2f11aefe744af1d93c6d9f99bb  $official" | shasum -a 256 -c - > /dev/null
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/mono-pack.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
tar -xf "$official" -C "$work"
name=wine-mono-10.4.1
drawing=$work/$name/lib/mono/gac/System.Drawing/4.0.0.0__b03f5f7f11d50a3a/System.Drawing.dll
[ -f "$drawing" ] || { echo "官方附件里没有 System.Drawing" >&2; exit 1; }
chmod -R u+w "$work/$name"
"$here/drawing.sh" "$runtime" "$work/$name" "$compiler/drawing" "$work/System.Drawing.dll"
cp "$work/System.Drawing.dll" "$drawing"
# 只换本来就有的两个：编译器要是还带了别的库，随包发就多出一份许可，那是编的参数错了
[ "$(find "$compiler" -maxdepth 1 -name '*.dll' | wc -l)" -eq 2 ] || { echo "编译器夹里不该有别的 dll" >&2; exit 1; }
for arch in x86_64 x86; do cp "$compiler/libmono-2.0-$arch.dll" "$work/$name/bin/"; done
"$here/precompile.sh" "$runtime" "$work/$name" "$compiler" "$work/cache"
"$here/check.sh" "$runtime" "$work/$name" "$work/cache"
mv "$work/cache" "$work/$name/lib/mono/aot-cache"
cat > "$work/$name/lib/mono/aot-cache/README.txt" << 'END'
These files are the machine code of the class libraries next to them, compiled ahead of time so that programs start faster.
Mono checks each one against its library and compiles on the fly when it does not match. Deleting this folder is safe.
Made by base/mono/pack.sh in https://github.com/LexZeon/keainie with the Mono built from patches/mono, which also
replaces bin/libmono-2.0-*.dll and System.Drawing.dll here: source https://github.com/wine-mono/mono commit
1c2dfe7443db0c9d4d0c3195f657d567ca7c3ebb and the patches in that folder, MIT. Every other file is the official one.
END
# 同样的东西打两回，出来一样：名字排好、时间写死、不带这台机器的用户
find "$work/$name" -exec touch -h -t 202601010000.00 {} +
(cd "$work" && find "$name" ! -type d | LC_ALL=C sort) > "$work/list"
package=$out/$name-keainie2.tar.xz
COPYFILE_DISABLE=1 tar -c --xz --options xz:compression-level=9 --uid 0 --gid 0 --uname '' --gname '' --no-mac-metadata \
    -C "$work" -f "$package" -T "$work/list"
(cd "$out" && shasum -a 256 "${package##*/}" | tee "${package##*/}.sha256")
stat -f '%z %N' "$package"
