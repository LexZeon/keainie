#!/bin/bash
# SPDX-License-Identifier: MIT
# 拿一个 C 程序去问真 Windows：推到出题分支 ask-1 到 ask-6 里空着的一条（强推，不进 main），在 CI 的 Windows Server 2025 上编好、
# 照每个参数串跑一遍，把它打的话原样取回来，一行一个「答 …」。约 1 分半。这台机器上最多六份一起问，多的排队。
#   tools/ask-windows/ask.sh <程序.c> "<链接的库，-l…>" "<参数串 1>" "<参数串 2>" …
# 程序带一份兼容声明（Windows 10），没有它，分层的子窗口这类 Windows 8 以后的东西会建不出来。CI 上没有显卡（WARP）、没接显示器。
# ASK_BITS=32 时问的是 32 位程序：CI 上的 gcc 编不出 32 位的，在这台机器上编好（i686-w64-mingw32-gcc）一起推过去。
# ASK_ON=windows-2022 问的是 Windows Server 2022，平常是 windows-2025。
# ASK_CL=1 时在 CI 上用微软的编译器和公开的 Windows SDK 编（mingw 没有的 WinRT 类型用得上），.c 和 .cpp 都行，库写成 x.lib。
# 写 WinRT 的系统类以前，先问它的接口长什么样：ASK_CL=1 … winmd.cpp "ole32.lib oleaut32.lib rometadata.lib" "Windows.Globalization Windows.Globalization.ICalendar"。
# 要 gh 登录过、能推这个仓库。
set -euo pipefail
file=${1:?哪个 .c} libs=${2?链接哪些库，没有就写空的 \"\"}
shift 2
[ -f "$file" ] || { echo "没有 $file" >&2; exit 1; }
case $file in /*) ;; *) file=$PWD/$file ;; esac
cd "$(dirname "$0")/../.."
for word in "$libs" "$@"; do
    case $word in *[!A-Za-z0-9_,.\ -]*) echo "参数里只能有字母、数字、空格和 _ , . -：$word" >&2; exit 1 ;; esac
done
build="gcc -O1 -static -o one.exe one.c $libs"
work=$(mktemp -d)
source=one.c
if [ "${ASK_CL:-0}" = 1 ]; then
    [ "${file##*.}" = cpp ] && source=one.cpp
    build='cmd //c one.bat'
    # shellcheck disable=SC2016
    printf '%s\r\n' '@echo off' \
        'for /f "usebackq delims=" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -property installationPath`) do call "%%i\VC\Auxiliary\Build\vcvars64.bat" > nul' \
        "cl /nologo /utf-8 /O1 /MT /EHsc /std:c++20 /Fe:one.exe $source $libs /link /MANIFEST:NO" > "$work/one.bat"
fi
slot=
trap 'rm -rf "${work:?}"; [ -z "$slot" ] || rm -rf "${slot:?}"' EXIT
trap 'exit 130' INT TERM
if [ "${ASK_BITS:-64}" = 32 ]; then
    build='chmod +x one.exe'
    read -ra words <<< "$libs"
    i686-w64-mingw32-gcc -O1 -static -o "$work/one.exe" "$file" ${words[@]+"${words[@]}"}
fi
# 占一条分支：一个文件夹一条，里头记着是谁占的；占的人已经没了的收回来
while [ -z "$slot" ]; do
    for n in 1 2 3 4 5 6; do
        lock=/tmp/keainie-ask-$UID-$n
        if mkdir "$lock" 2>/dev/null; then
            echo $$ > "$lock/pid"
            slot=$lock branch=ask-$n
            break
        fi
        owner=$(cat "$lock/pid" 2>/dev/null || true)
        if [ -n "$owner" ] && ! kill -0 "$owner" 2>/dev/null; then rm -rf "${lock:?}"; fi
    done
    [ -n "$slot" ] || sleep 2
done
cat > "$work/answers.yml" <<YML
name: answers
on:
  workflow_dispatch:
permissions:
  contents: read
jobs:
  ask:
    runs-on: ${ASK_ON:-windows-2025}
    timeout-minutes: 10
    defaults:
      run:
        shell: bash
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      - name: 跑
        run: |
          $build
YML
cat > "$work/one.exe.manifest" <<'XML'
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility></assembly>
XML
for args in "$@"; do echo "          echo \"答 == $args\"; { timeout 60 ./one.exe $args 2>&1 || echo \"!! 退出码 \$?\"; } | sed 's/^/答 /'" >> "$work/answers.yml"; done
export GIT_INDEX_FILE=$work/index
git read-tree HEAD
if [ "${ASK_BITS:-64}" = 32 ]; then
    git update-index --add --cacheinfo "100644,$(git hash-object -w "$work/one.exe"),one.exe"
fi
if [ -f "$work/one.bat" ]; then
    git update-index --add --cacheinfo "100644,$(git hash-object -w "$work/one.bat"),one.bat"
fi
for item in "$file:$source" "$work/one.exe.manifest:one.exe.manifest" "$work/answers.yml:.github/workflows/answers.yml"; do
    git update-index --add --cacheinfo "100644,$(git hash-object -w "${item%:*}"),${item##*:}"
done
commit=$(echo "探针出题（只为用 CI 上的真 Windows）" | git commit-tree "$(git write-tree)" -p HEAD)
unset GIT_INDEX_FILE
git push -q -f origin "$commit:refs/heads/$branch" 2> "$work/push" || { cat "$work/push" >&2; exit 1; }
sleep 5
gh workflow run answers.yml --ref "$branch" > /dev/null
run=
for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 5
    run=$(gh run list --workflow answers.yml --branch "$branch" --limit 5 --json databaseId,headSha --jq ".[] | select(.headSha==\"$commit\") | .databaseId" | sed -n 1p)
    [ -n "$run" ] && break
done
[ -n "$run" ] || { echo "CI 没起来" >&2; exit 1; }
gh run watch "$run" --interval 10 > /dev/null 2>&1 || true
[ "$(gh run view "$run" --json conclusion --jq .conclusion)" = success ] || { gh run view "$run" --log | grep -a 'error' | sed -n 1,20p; echo "CI 上没做成：gh run view $run" >&2; exit 1; }
gh run view "$run" --log | cut -f3- | cut -c30- | grep -a '^答 ' | tr -d '\r' > "$work/answers"
[ "$(grep -c '^答 == ' "$work/answers")" = $# ] || { echo "只答了一部分" >&2; exit 1; }
cat "$work/answers"
if grep '^答 !! ' "$work/answers" >&2; then echo "有一趟没跑完" >&2; exit 1; fi
