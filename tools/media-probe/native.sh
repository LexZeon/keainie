#!/bin/bash
# SPDX-License-Identifier: MIT
# 解码器 Mac 那一半（base/media/unix）单独试，不用 Wine：小视频每一幅和真 Windows 比，再把码流改坏了喂，不许崩。约 10 秒。
# native.sh [改坏几份=4000]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
media=$here/../../base/media
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
build() {
    clang++ -std=c++17 -Wall -Wextra -Werror -fobjc-arc -mmacosx-version-min=15.0 -I "$media" "$@" "$here/native.mm" "$media/unix/decode.mm" \
        -framework VideoToolbox -framework CoreMedia -framework CoreVideo -framework Foundation
}
build -O2 -o "$work/native" &
build -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=undefined -o "$work/checked"
wait $!
"$work/native" 比 "$here/answers/windows-11.tsv" "$here/streams"
"$work/native" 撑 "$here/streams"
ASAN_OPTIONS=symbolize=0 UBSAN_OPTIONS=symbolize=0 "$work/checked" 坏 "$here/streams" "${1:-4000}"
