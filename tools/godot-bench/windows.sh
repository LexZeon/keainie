#!/bin/bash
# SPDX-License-Identifier: MIT
# 同一个场景在真 Windows 上（CI 的 Windows Server 2025，微软的软件渲染器 WARP）跑一遍，把图收回来当标准。
#   tools/godot-bench/windows.sh <出图文件夹> <哪几步，逗号隔开>…
# 一个参数开一次 Godot。推的是只为出题用的分支 dxc-probe（和 d3d12-probe/ask.sh 同一条，别同时跑），不碰工作区、不碰 main。要 gh。
set -eu
[ $# -ge 2 ] || { echo "用法：windows.sh <出图文件夹> <哪几步>…" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd) root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$1" && out=$(cd "$1" && pwd) && shift
url="" sum="" exe=""
# shellcheck source-path=SCRIPTDIR
. "$here/version.sh"
work=$(mktemp -d) && trap 'rm -rf "$work"' EXIT
cat > "$work/answers.yml" <<YML
name: answers
on:
  workflow_dispatch:
permissions:
  contents: read
jobs:
  ask:
    runs-on: windows-2025
    timeout-minutes: 40
    defaults:
      run:
        shell: bash
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      - name: Godot
        run: |
          curl -fsSL -o g.zip $url
          echo "$sum *g.zip" | sha256sum -c
          /c/Windows/System32/tar.exe -xf g.zip
          mkdir -p out
          show() { echo "==== 文件 \$1 \$(sha256sum < "\$1" | cut -c1-64) ===="; base64 -w 76 "\$1"; echo "==== 文件结束 ===="; }
YML
for steps in "$@"; do
    [[ $steps =~ ^[a-z0-9_,]+$ ]] || { echo "哪几步只能是名字和逗号：$steps" >&2; exit 2; }
    cat >> "$work/answers.yml" <<YML
          timeout 900 ./${exe%.exe}_console.exe --path tools/godot-bench/scene --rendering-driver d3d12 -- "\$(cygpath -w "\$PWD/out")" $steps 2>&1 | tail -40 || true
          for f in out/*.png; do show "\$f"; done; rm -f out/*.png
YML
done
cd "$root"
export GIT_INDEX_FILE=$work/index
git read-tree HEAD
for f in project.godot main.tscn main.gd; do git update-index --add --cacheinfo "100644,$(git hash-object -w "$here/scene/$f"),tools/godot-bench/scene/$f"; done
git update-index --add --cacheinfo "100644,$(git hash-object -w "$work/answers.yml"),.github/workflows/answers.yml"
commit=$(echo "探针出题（只为用 CI 上的真 Windows）" | git commit-tree "$(git write-tree)" -p HEAD)
unset GIT_INDEX_FILE
git push -q -f origin "$commit:refs/heads/dxc-probe"
sleep 5
gh workflow run answers.yml --ref dxc-probe > /dev/null
run=
for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 6
    run=$(gh run list --workflow answers.yml --limit 5 --json databaseId,headSha --jq ".[] | select(.headSha==\"$commit\") | .databaseId" | head -1)
    [ -n "$run" ] && break
done
[ -n "$run" ] || { echo "CI 没起来" >&2; exit 1; }
echo "CI 第 $run 次"
gh run watch "$run" --interval 15 > /dev/null 2>&1 || true
gh run view "$run" --log > "$out/ci.log"
python3 -I - "$out" <<'PY'
import base64, hashlib, os, sys
out, name, digest, text = sys.argv[1], None, None, []
for line in open(out + "/ci.log", encoding="utf-8", errors="replace"):
    part = line.rstrip("\n").split("\t", 2)
    said = part[2].split(" ", 1)[1] if len(part) == 3 and " " in part[2] else ""
    if said.startswith("==== 文件 ") and said.endswith("===="):
        _, _, name, digest, _ = said.split(" ")
        text = []
    elif said.startswith("==== 文件结束"):
        data = base64.b64decode("".join(text))
        assert hashlib.sha256(data).hexdigest() == digest, name
        open(os.path.join(out, os.path.basename(name)), "wb").write(data)
        name = None
    elif name:
        text.append(said.strip())
PY
grep -a '步 \|驱动 \|烤 \|ERROR' "$out/ci.log" | cut -f3 | cut -c30-230 | head -60
