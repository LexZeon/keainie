#!/bin/bash
# SPDX-License-Identifier: MIT
# 把没提交的新题推到草稿分支 answers-probe，让 answers.yml 在真 Windows 上跑两遍（ADR 0294）。
#
# 用法：tools/base-round/push-probe.sh "说明" 文件...
#
# 以前每轮手敲：临时 index、commit-tree、push、workflow run 两次。ADR 0294 那一轮在 zsh 里写了 `$C:refs/...`，
# zsh 把 `:r` 当成修饰符，推送失败了，两次运行跑的还是旧分支。这里用 bash，变量都带花括号；推完核对远端是不是这个提交，
# 再开两次运行，打出两个运行号。只用仓库自己的 HEAD 和给的文件，别的没提交的改动不带上。
set -euo pipefail

if [ $# -lt 2 ]; then
    echo "用法：$0 \"说明\" 文件..." >&2
    exit 2
fi
message=$1
shift
top=$(git rev-parse --show-toplevel)
cd "$top"

index=$(mktemp "${TMPDIR:-/tmp}/probe-index.XXXXXX")
trap 'rm -f "${index}"' EXIT
GIT_INDEX_FILE=${index} git read-tree HEAD
GIT_INDEX_FILE=${index} git add -- "$@"
tree=$(GIT_INDEX_FILE=${index} git write-tree)
commit=$(git commit-tree "${tree}" -p HEAD -m "${message}")
git push -f -q origin "${commit}:refs/heads/answers-probe"
remote=$(git ls-remote origin refs/heads/answers-probe | cut -f1)
if [ "${remote}" != "${commit}" ]; then
    echo "远端的 answers-probe 是 ${remote}，不是刚推的 ${commit}" >&2
    exit 1
fi
echo "推了 ${commit}"
before=$(gh run list -w answers.yml -b answers-probe -L 1 --json databaseId -q '.[0].databaseId // 0')
gh workflow run answers.yml --ref answers-probe >/dev/null
sleep 5
gh workflow run answers.yml --ref answers-probe >/dev/null
# 等两次都登记上，只认这个提交的
for _ in $(seq 1 12); do
    runs=$(gh run list -w answers.yml -b answers-probe -L 4 --json databaseId,headSha \
        -q ".[] | select(.headSha == \"${commit}\" and .databaseId > ${before}) | .databaseId")
    if [ "$(echo "${runs}" | grep -c .)" -ge 2 ]; then
        echo "${runs}"
        exit 0
    fi
    sleep 5
done
echo "两次运行没都登记上，看 gh run list -b answers-probe" >&2
exit 1
