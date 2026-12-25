#!/bin/bash
# SPDX-License-Identifier: MIT
# 出题：让 CI 上的真 Windows 跑一遍 aac.cpp，取回答案。ask-aac.sh <放哪个文件夹>，约 3 分钟。
#   server.tsv、server32.tsv  windows-2025（服务器版，先装「媒体基础」这个功能），64 位和 32 位的程序各答一遍
#   client.tsv、client32.tsv  windows-11-arm（客户端版，两种程序都由系统翻译着跑）
#   *-pcm/                    解出来的声音整段（32 位浮点，满幅 32768），拿来量误差，不进仓库
# 程序在这台机器上编好推过去（CI 上的 gcc 编不出 32 位的）。推到出题分支 answers-media（强推，只为用 CI，不进 main）；
# 推的只有这份题和流程，单独一个没有来历的提交。要 gh 登录过、能推这个仓库。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
out=${1:?放哪个文件夹}
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
cd "$here" # 小声音是照这里的相对路径夹进去的
for pair in x86_64:aac.exe i686:aac32.exe:-Wl,--large-address-aware; do # 32 位的认 2 GB 以上的地址（high 那几行要）
    IFS=: read -r compiler exe more <<< "$pair"
    # shellcheck disable=SC2086 # 没有就什么都不给
    "$compiler-w64-mingw32-g++" -std=c++17 -O2 -Wall -Wextra -Werror -Wno-missing-field-initializers -Wa,-W -static $more -o "$work/$exe" aac.cpp \
        -lmfplat -lmfuuid -lole32 -loleaut32 -luuid -lstrmiids -lwmcodecdspuuid
done
cd "$repo"
cat > "$work/answers.yml" <<'YML'
name: answers
on:
  workflow_dispatch:
permissions:
  contents: read
jobs:
  ask:
    strategy:
      fail-fast: false
      matrix:
        include:
          - { os: windows-2025, name: server }
          - { os: windows-11-arm, name: client }
    runs-on: ${{ matrix.os }}
    timeout-minutes: 20
    defaults:
      run:
        shell: bash
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      - name: 是哪一种 Windows、有没有媒体基础
        shell: pwsh
        continue-on-error: true
        run: |
          (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').InstallationType
          Test-Path C:\Windows\System32\mfplat.dll, C:\Windows\System32\MSAudDecMFT.dll, C:\Windows\SysWOW64\MSAudDecMFT.dll
          if ('${{ matrix.name }}' -eq 'server') { Install-WindowsFeature Server-Media-Foundation | Format-List }
          Test-Path C:\Windows\System32\mfplat.dll, C:\Windows\System32\MSAudDecMFT.dll, C:\Windows\SysWOW64\MSAudDecMFT.dll
      - name: 答
        continue-on-error: true
        timeout-minutes: 12
        run: |
          for bits in "" 32; do
            mkdir -p "${{ matrix.name }}$bits-pcm"
            ./aac$bits.exe --keep "${{ matrix.name }}$bits-pcm" | tr -d '\r' > "${{ matrix.name }}$bits.tsv" || true
          done
          wc -l *.tsv
      - uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2
        with:
          name: said-${{ matrix.name }}
          path: |
            *.tsv
            *-pcm
          retention-days: 1
YML
export GIT_INDEX_FILE=$work/index
for item in "$work/aac.exe:aac.exe" "$work/aac32.exe:aac32.exe"; do
    git update-index --add --cacheinfo "100755,$(git hash-object -w "${item%:*}"),${item##*:}"
done
git update-index --add --cacheinfo "100644,$(git hash-object -w "$work/answers.yml"),.github/workflows/answers.yml"
commit=$(echo "解码器出题（只为用 CI 上的真 Windows）" | git commit-tree "$(git write-tree)")
unset GIT_INDEX_FILE
git push -q -f origin "$commit:refs/heads/answers-media"
sleep 5
gh workflow run answers.yml --ref answers-media > /dev/null
run=
for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 6
    run=$(gh run list --workflow answers.yml --branch answers-media --limit 5 --json databaseId,headSha --jq ".[] | select(.headSha==\"$commit\") | .databaseId" | sed -n 1p)
    [ -n "$run" ] && break
done
[ -n "$run" ] || { echo "CI 没用上这个提交 $commit" >&2; exit 1; }
gh run watch "$run" --interval 10 > /dev/null 2>&1 || true
gh run download "$run" --dir "$work/said"
gh run view "$run" --log | grep -a -E 'True|False|Server|Client|Success' | cut -f1,3- | cut -c1-120 | sed -n 1,30p
for one in "$work"/said/*/; do cp -R "$one". "$out/"; done
for one in "$out"/*.tsv; do
    grep -a '^MF/' "$one" > "$work/rows" || true
    cp "$work/rows" "$one"
    echo "$(basename "$one") $(wc -l < "$one") 行 $(tail -1 "$one" | cut -c1-20)"
done
echo "CI 第 $run 次"
