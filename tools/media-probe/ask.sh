#!/bin/bash
# SPDX-License-Identifier: MIT
# 出题：让 CI 上的真 Windows 跑一遍 h264.cpp，取回答案。ask.sh <放哪个文件夹>，约 2～4 分钟。AAC 的那份题用 ask-aac.sh
#   server.tsv  windows-2025（服务器版，先装「媒体基础」这个功能；装完要重启才有的话就是空的）
#   client.tsv  windows-11-arm（客户端版，x86_64 的程序由系统翻译着跑）
# 推到出题分支 answers-media（强推，只为用 CI，不进 main）。要 gh 登录过、能推这个仓库。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
out=${1:?放哪个文件夹}
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
cd "$repo"
cat > "$work/answers.yml" <<'YML'
name: answers
on:
  workflow_dispatch:
permissions:
  contents: read
jobs:
  server:
    runs-on: windows-2025
    timeout-minutes: 15
    defaults:
      run:
        shell: bash
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      - name: 编
        run: |
          cd tools/media-probe
          g++ -std=c++17 -O2 -Wall -Wextra -Wno-missing-field-initializers -static -o h264.exe h264.cpp -lmfplat -lmfuuid -lole32 -loleaut32 -ld3d11 -ldxgi -luuid -lstrmiids -lwmcodecdspuuid
      - uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2
        with:
          name: probe
          path: tools/media-probe/h264.exe
          retention-days: 1
      - name: 装媒体基础
        shell: pwsh
        continue-on-error: true
        run: Install-WindowsFeature Server-Media-Foundation | Format-List
      - name: 答
        continue-on-error: true
        timeout-minutes: 4
        run: |
          cd tools/media-probe
          echo "==== 答案开始 ===="
          ./h264.exe | tr -d '\r' || true
          echo "==== 答案结束 ===="
  client:
    needs: server
    if: always()
    runs-on: windows-11-arm
    timeout-minutes: 15
    defaults:
      run:
        shell: bash
    steps:
      - uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8.0.2
        with:
          name: probe
      - name: 答
        continue-on-error: true
        timeout-minutes: 4
        run: |
          echo "==== 答案开始 ===="
          ./h264.exe | tr -d '\r' || true
          echo "==== 答案结束 ===="
YML
export GIT_INDEX_FILE=$work/index
git read-tree HEAD
git add tools/media-probe
git update-index --add --cacheinfo "100644,$(git hash-object -w "$work/answers.yml"),.github/workflows/answers.yml"
commit=$(echo "解码器出题（只为用 CI 上的真 Windows）" | git commit-tree "$(git write-tree)" -p HEAD)
unset GIT_INDEX_FILE
git push -q -f origin "$commit:refs/heads/answers-media"
sleep 5
gh workflow run answers.yml --ref answers-media > /dev/null
run=
for _ in 1 2 3 4 5 6; do
    sleep 6
    run=$(gh run list --workflow answers.yml --limit 5 --json databaseId,headSha --jq ".[] | select(.headSha==\"$commit\") | .databaseId" | head -1)
    [ -n "$run" ] && break
done
[ -n "$run" ] || { echo "CI 没用上这个提交 $commit" >&2; exit 1; }
gh run watch "$run" --interval 10 > /dev/null 2>&1 || true
gh run view "$run" --log > "$work/ci.log"
python3 -I - "$work/ci.log" "$out" <<'PY'
import os, sys
log, out = sys.argv[1:]
said = {}
for line in open(log, encoding="utf-8", errors="replace"):
    parts = line.rstrip("\n").split("\t", 2) # 活的名字、步骤的名字、时间戳空一格再是正文
    if len(parts) == 3 and " " in parts[2]: said.setdefault(parts[0], []).append(parts[2].split(" ", 1)[1])
for job, lines in said.items():
    if "==== 答案开始 ====" not in lines: print(job, "没答"); continue
    rows = [one for one in lines[lines.index("==== 答案开始 ====") + 1:] if one.startswith("MF/")]
    open(os.path.join(out, job + ".tsv"), "w", encoding="utf-8").write("\n".join(rows) + "\n")
    print(job, len(rows), "行", "到底了" if rows and rows[-1].startswith("MF/done") else "没跑到底")
PY
echo "CI 第 $run 次"
