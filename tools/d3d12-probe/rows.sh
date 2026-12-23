# shellcheck shell=bash
# SPDX-License-Identifier: MIT
# 探针的哪些行拿来逐字比（judge.sh、repeat.sh、store.sh 共用，source 进去用）：
#   same < 探针打的 > 要比的
# 不比的：显卡自己的事（info_、报的能力，judge.sh 另外查）、占多大（另外查），和 answers/gaps.tsv 里知道还没做的。
rows_here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
same() {
    grep -v -E '^D3D12/(info_|adapter	|can_create_12|feature_level_max|shader_model|root_signature|options|architecture|virtual_address|heap_need)' |
        awk -F '\t' 'FNR == NR { if ($0 !~ /^#/) gap["D3D12/" $1] = 1; next } !($1 in gap)' "$rows_here/answers/gaps.tsv" -
}
