#!/bin/bash
# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0322。只验本地已经核准的两个归档，既不下载也不安装进用户的家。标准输出留给逐文件表。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
old=${1:?keainie-base-0.1.0.tar.xz} new=${2:?keainie-base-0.1.1.tar.xz} sum=${3:?验收的新包 sha256}
[ "$(basename "$old")" = keainie-base-0.1.0.tar.xz ]
[ "$(basename "$new")" = keainie-base-0.1.1.tar.xz ]
[[ $sum =~ ^[a-f0-9]{64}$ ]]
# 旧包的大小和摘要见 crates/keainie-wine/src/pins.rs。
[ "$(stat -f %z "$old")" = 73465004 ]
[ "$(shasum -a 256 "$old" | cut -d' ' -f1)" = b2915d876f33bd2a5be7209335e6c4d0ae67b71c16b5bf8b00fe03776c2c60e9 ]
[ "$(shasum -a 256 "$new" | cut -d' ' -f1)" = "$sum" ]
work=$(mktemp -d "${TMPDIR:-/tmp}/packages.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
python3 -I "$here/package.py" compare "$old" "$new"
tar -xJf "$old" -C "$work"
tar -xJf "$new" -C "$work"
python3 -I "$here/package.py" check "$work/keainie-base-0.1.1" --mesa >&2
"$here/test-switch.sh" "$work/keainie-base-0.1.0" "$work/keainie-base-0.1.1" >&2
