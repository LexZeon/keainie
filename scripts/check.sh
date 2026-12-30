#!/bin/bash
# SPDX-License-Identifier: MIT
# 提交前的一键检查（B65，ADR 0113）：和 CI 跑的一样，再加 shellcheck、actionlint 和开发工具的自测。哪一步失败就停在哪一步。
# 没装的工具（shellcheck、actionlint、cargo-deny、swiftc）会说怎么装并跳过；CI 里 cargo-deny 和 Swift 测试照样跑。
set -euo pipefail
cd "$(dirname "$0")/.."

step=0
run() {
    step=$((step + 1))
    printf '\n== %s. %s\n' "$step" "$1"
    shift
    "$@"
}
skip() {
    step=$((step + 1))
    printf '\n== %s. 跳过：%s\n' "$step" "$1"
}

# 名单跟着 git 走：以前写 tools/*/*.sh，再深一层的文件夹就漏了。zsh 写的构建脚本 shellcheck 不认，不查
shell_scripts=()
while IFS= read -r f; do
    grep -q zsh < <(head -1 "$f") || shell_scripts+=("$f")
done < <(git ls-files '*.sh')

ascii_check() {
    # macOS 自带的 bash 3.2 在 ASCII 环境下会把紧跟在变量后面的中文当成变量名的一部分
    git ls-files -z '*.sh' '.github/workflows/*.yml' |
        xargs -0 perl -ne 'if (/\$[A-Za-z_]\w*[^\x00-\x7f]/) { print "$ARGV:$.: $_"; $bad = 1 } close ARGV if eof; END { exit($bad ? 1 : 0) }'
}

# 临时文件夹建不出来（磁盘满了）还往下走，路径就是空的：cd "" 在 bash 3.2 里算成功、留在原地，末尾收拾的就成了当前文件夹
mktemp_check() {
    local f bad=0
    for f in "${shell_scripts[@]}"; do
        awk '/^set -[a-z]*e/ { exit } /^[^#]*mktemp -d/ && !/\|\|/ && !/&& trap/ { print FILENAME ":" FNR ": " $0; bad = 1 } END { exit bad }' "$f" || bad=1
    done
    return "$bad"
}

run "脚本里变量后面不能直接跟中文" ascii_check
run "临时文件夹建不出来就停" mktemp_check

# 起底座不说家在哪，C 盘、登记项就写进默认的 ~/.keainie/base：二十几个脚本这样写了半个月才发现（2026-12-25）
base_home_check() {
    local f bad=0
    while IFS= read -r f; do
        grep -qE 'KEAINIE_(BASE_)?HOME' "$f" && continue
        echo "${f}：起了底座，没给 KEAINIE_HOME"
        bad=1
    done < <(git grep -lE '^[^#]*--ntdll-start"?( [^<]|,)' -- 'tools/*.sh' 'tools/*.py' 'scripts/*.sh')
    return "$bad"
}

run "起底座的脚本都用自己的文件夹" base_home_check

adr_dates() {
    # ADR 的日期写本机的日子（date +%F）。答案机日志里的时间是 UTC，照着写过，四条 ADR 写成了第二天（ADR 0264 那一轮改正）
    local today
    today=$(date +%F)
    awk -v today="$today" '/^- 日期：/ { d = $0; sub(/^- 日期：/, "", d); d = substr(d, 1, 10)
        if (d > today) { print FILENAME ": " $0 "（本机今天是 " today "）"; bad = 1 } } END { exit bad }' "${1:-docs/adr/}"*.md
}

run "ADR 的日期不晚于今天" adr_dates

adr_index() {
    # ADR 目录（docs/adr/README.md）每一行三列：编号、决定、状态。27 行漏了状态（ADR 0265 那一轮补上）
    awk -F'|' '/^\| \[[0-9]{4}\]/ && NF != 5 { print FILENAME ":" FNR ": 不是三列：" substr($0, 1, 60); bad = 1 } END { exit bad }' \
        "${1:-docs/adr/README.md}"
}

run "ADR 目录每行三列" adr_index
if command -v shellcheck >/dev/null; then
    run "shellcheck（警告以上）" shellcheck -S warning "${shell_scripts[@]}"
else
    skip "没装 shellcheck（brew install shellcheck）"
fi
if command -v actionlint >/dev/null; then
    run "actionlint" actionlint
else
    skip "没装 actionlint（brew install actionlint）"
fi
if [ "${1:-}" = --static ]; then exit 0; fi # 夜验后续按工作区和架构分包，避开真窗口
run "bench.sh 的去隐私自测" scripts/bench.sh --self-test
run "人流统计脚本的自测" tools/nt-traffic/traffic.sh --self-test
run "对标准答案脚本的自测" tools/nt-answers/answers.sh --self-test
run "底座逐题比、接答案的自测" tools/base-round/test.sh
run "数译文里局部数组的自测" tools/shader-corpus/test.sh
run "没人在用电脑才开窗口的自测（假的闲多久）" tools/milestones/idle-test.sh
run "开真游戏那一套的自测（假游戏、假键鼠，不开窗口）" tools/game-drive/test.sh
run "一句话安装脚本的自测" scripts/test-install.sh
run "装 Keainie.app 的自测" scripts/test-install-app.sh
run "打包 Keainie.app 的自测" scripts/test-package-app.sh
run "界面文字都从语言文件取（ADR 0213）" python3 -I tools/locale-move/left.py --check
run "cargo fmt" cargo fmt --all --check
run "cargo clippy" cargo clippy --all-targets -- -D warnings
run "cargo test" cargo test --all
if cargo deny --version >/dev/null 2>&1; then
    run "cargo deny" cargo deny check
else
    skip "没装 cargo-deny（cargo install --locked cargo-deny@0.22.3）"
fi
run "底座（base/，单独的工作区）" scripts/check-base.sh
if xcrun -f swiftc >/dev/null 2>&1; then
    run "Keainie.app 的 Swift 测试" scripts/test-swift.sh
else
    skip "没有 swiftc（xcode-select --install），Swift 测试留给 CI"
fi

printf '\n全部通过（%s 步）\n' "$step"
