#!/bin/zsh
# 拿 bgfx 自带的示例当「真的 D3D12 程序」逐个跑（ADR 0182）：编 64 位的全部示例，放到示例的资源目录旁边，
# 每个在指定环境里跑最多 15 秒，记下撑满了没有、退出码、没写完的地方（DXMT 的 `is not implemented`、我们自己的「没做」）、别的报错、启动记录。
# bgfx 的源码由 build.sh 按钉死的提交放在 ~/.keainie/build/bgfx（BSD-2，不进本仓库）。示例在 D3D12 下加载 DXIL 着色器。
#
# 用法：tools/bgfx-bench/examples.sh build
#       tools/bgfx-bench/examples.sh run <环境> <结果.tsv> [--d3d12|--d3d11|…]
# 跑 DXMT 的 D3D12 测试版：先 export KEAINIE_DXMT=<测试版目录>（ADR 0170）；跑 vkd3d：环境设成 --graphics wined3d，不设 KEAINIE_DXMT。
# 跑我们自己的 D3D12：环境设成 --graphics keainie-d3d12，KEAINIE_D3D12=<build.sh 编出来的文件夹>。
# 只停自己启动的示例（按 exe 的完整路径找）。
set -euo pipefail
here=${0:A:h}; root=${here:h:h}
work=${KEAINIE_BUILD:-$HOME/.keainie/build}/bgfx
runs=$root/target/bgfx-examples

case ${1:-} in
build)
    [ -d "$work/bgfx" ] || { echo "先跑 tools/bgfx-bench/build.sh 取 bgfx 的源码" >&2; exit 1; }
    mingw=$(brew --prefix mingw-w64)
    # GENie 编完示例会去掉调试符号，用 $(MINGW)/bin/objcopy
    ln -sf "$mingw/toolchain-x86_64/bin/x86_64-w64-mingw32-objcopy" "$work/mingw-x86_64/bin/objcopy"
    cd "$work/bgfx"
    ../bx/tools/bin/darwin/genie --with-examples --gcc=mingw-gcc gmake >/dev/null
    projects=(${=$(sed -n 's/^PROJECTS := //p' .build/projects/gmake-mingw-gcc/Makefile)})
    MINGW=$work/mingw-x86_64 make -R -s -C .build/projects/gmake-mingw-gcc config=release64 -j"$(sysctl -n hw.ncpu)" $projects
    mkdir -p "$runs"
    for item in examples/runtime/*; do [ -e "$runs/${item:t}" ] || ln -s "$PWD/$item" "$runs/${item:t}"; done
    find .build/win64_mingw-gcc/bin -name 'example-*Release.exe' -exec cp {} "$runs/" \;
    cp LICENSE "$runs/LICENSE-bgfx"
    ls "$runs"/example-*Release.exe | wc -l
    ;;
run)
    env_name=${2:?要环境名}; out=${3:?要结果文件}; renderer=${4:---d3d12}
    keainie=$root/target/release/keainie; logs=$HOME/.keainie/logs
    : > "$out"
    for exe in "$runs"/example-*Release.exe; do
        # 最新的启动记录：用 zsh 按修改时间排（om），不用 ls -t | head —— 记录一多，head 先关管道，ls 收到 SIGPIPE，pipefail 让脚本退出
        newest=("$logs"/"$env_name"-*.log(N.om[1])); before=${newest[1]:-}
        # keainie run 等程序退出才回来：放后台，看它还在不在
        "$keainie" run "$env_name" "$exe" -- "$renderer" > /dev/null 2>&1 &
        runner=$!; t=0; state=撑满
        while (( t < 15 )); do
            sleep 1; t=$((t+1))
            kill -0 $runner 2>/dev/null || { state="${t} 秒退出"; break; }
        done
        if [[ $state == 撑满 ]]; then pkill -f "$exe" || true; sleep 2; pkill -9 -f "$exe" 2>/dev/null || true; fi
        code=0; wait $runner 2>/dev/null || code=$?
        [[ $state == 撑满 ]] || state="${state}（退出码 ${code}）"
        sleep 1
        newest=("$logs"/"$env_name"-*.log(N.om[1])); log=${newest[1]:-}; [[ $log == "$before" ]] && log=""
        missing=""; other=""
        if [[ -n $log ]]; then
            missing=$(grep -a "is not implemented" "$log" | sed -E 's/.*src\/d3d12\///; s/ is not implemented.*//' | sort -u | tr '\n' ' ' || true)
            missing+=$(grep -a "^keainie-d3d12: 没做" "$log" | sed 's/^keainie-d3d12: 没做 //' | sort -u | tr '\n' '；' || true)
            other=$(grep -a -E "^err:|Unhandled exception|FATAL" "$log" | grep -v "CheckFeatureSupport: unhandled feature\|is not implemented" \
                | sed -E 's/[0-9a-f]{4}:err/err/' | sort -u | head -3 | tr '\n' '|' | cut -c1-300 || true)
        fi
        print -r -- "${exe:t}	$state	$missing	$other	${log:t}" >> "$out"
    done
    ;;
*)
    echo "用法：$0 build | run <环境> <结果.tsv> [--d3d12|--d3d11]" >&2; exit 2 ;;
esac
