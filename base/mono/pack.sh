#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# 把事先编好的系统库装进 Mono 附件：base/mono/pack.sh <底座运行时> <官方 wine-mono-10.4.1-x86.tar.xz> <编译器夹> <放哪>
# 出 <放哪>/wine-mono-10.4.1-keainie1.tar.xz 和 .sha256。官方的文件原样，只多 lib/mono/aot-cache 和一份说明。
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
"$here/precompile.sh" "$runtime" "$work/$name" "$compiler" "$work/cache"
"$here/check.sh" "$runtime" "$work/$name" "$work/cache"
mv "$work/cache" "$work/$name/lib/mono/aot-cache"
cat > "$work/$name/lib/mono/aot-cache/README.txt" << 'END'
These files are the machine code of the class libraries next to them, compiled ahead of time so that programs start faster.
Mono checks each one against its library and compiles on the fly when it does not match. Deleting this folder is safe.
Made by base/mono/pack.sh in https://github.com/LexZeon/keainie with the compiler built from patches/mono.
END
# 同样的东西打两回，出来一样：名字排好、时间写死、不带这台机器的用户
find "$work/$name" -exec touch -h -t 202601010000.00 {} +
(cd "$work" && find "$name" ! -type d | LC_ALL=C sort) > "$work/list"
package=$out/$name-keainie1.tar.xz
COPYFILE_DISABLE=1 tar -c --xz --options xz:compression-level=9 --uid 0 --gid 0 --uname '' --gname '' --no-mac-metadata \
    -C "$work" -f "$package" -T "$work/list"
(cd "$out" && shasum -a 256 "${package##*/}" | tee "${package##*/}.sha256")
stat -f '%z %N' "$package"
