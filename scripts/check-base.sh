#!/bin/bash
# SPDX-License-Identifier: MIT
# 底座（base/，单独的 Cargo 工作区，ADR 0119）的检查：fmt、clippy、test、deny。scripts/check.sh 和 CI 都会跑。
set -euo pipefail
cd "$(dirname "$0")/../base"
# 不和主工作区共用编译结果文件夹，免得互相等锁
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/../target}/base"
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all --locked
clang -Wall -Werror -fobjc-arc -fblocks -framework Foundation tests/drag-receipt.m -o "$CARGO_TARGET_DIR/drag-receipt"
"$CARGO_TARGET_DIR/drag-receipt"
clang -Wall -Werror -fobjc-arc -fblocks -framework Foundation tests/drag-formats.m -o "$CARGO_TARGET_DIR/drag-formats"
"$CARGO_TARGET_DIR/drag-formats"

# 真的执行 Windows 代码的部分只能是 x86_64 进程，在 Apple 芯片上经 Rosetta 跑
target=x86_64-apple-darwin
run_windows=
if grep -qx "$target" < <(rustup target list --installed 2>/dev/null); then
    run_windows=1
    cargo clippy --all-targets --locked --target "$target" -- -D warnings
    cargo test --all --locked --target "$target"
    # keainie-base 只占住低地址、打开旁边的 libbase_host.dylib（ADR 0246）。cargo test 不把 dylib 放到它旁边（测试用不拆开的
    # keainie-base-static），这里同一次编出这一对，不带参数跑一次：dylib 打开了、命令的代码在跑，才会说「用法」
    cargo build --locked --target "$target" -p base-host
    pair=$CARGO_TARGET_DIR/$target/debug/keainie-base
    said=$(KEAINIE_LANGUAGE=zh-Hans "$pair" 2>&1) && { echo "keainie-base 不带参数不该成功" >&2; exit 1; }
    case $said in
        *用法*) echo "keainie-base 和 libbase_host.dylib 合起来能跑" ;;
        *) echo "keainie-base 没跑到命令的代码：$said" >&2; exit 1 ;;
    esac
elif [ -n "${KEAINIE_BASE_REQUIRE_MINGW:-}" ]; then
    echo "没有 ${target} 的 Rust 标准库（rustup target add ${target}）" >&2
    exit 1
else
    echo "跳过执行 Windows 代码的测试：rustup target add ${target}"
fi

# 第 ① 关借用的 ntdll.dll：钉死来自哪个运行时版本和它的 sha256（ADR 0119 补充），对不上就停
ntdll=$HOME/.keainie/runtimes/keainie-wine-cx26.3.0-k6/keainie-wine-cx26.3.0/lib/wine/x86_64-windows/ntdll.dll
ntdll_sha256=f4abd1b6ecb12844c6691b058f3fb90896a616b9983ef3e136a399674033a41c
if [ -f "$ntdll" ]; then
    echo "$ntdll_sha256  $ntdll" | shasum -a 256 -c --quiet -
    KEAINIE_BASE_NTDLL=$ntdll cargo test --all --locked ${run_windows:+--target "$target"} -- --ignored
else
    echo "跳过用真 ntdll.dll 的测试：没装 keainie-wine-cx26.3.0-k6"
fi
# 自己写的 D3D12 → Metal（base/d3d12，ADR 0314）和 H.264 解码器（base/media，ADR 0316）：两半都带 -Werror 编一遍；Mac 那一半只许链系统的库。
# 跑起来对不对在整轮检查里比（tools/d3d12-probe/ours.sh，要底座和借来的 ntdll）
if command -v x86_64-w64-mingw32-g++ >/dev/null; then
    d3d12_out=$(mktemp -d)
    { d3d12/build.sh "$d3d12_out" && media/build.sh "$d3d12_out"; } > "$d3d12_out/build.txt" 2>&1 || { cat "$d3d12_out/build.txt" >&2; exit 1; }
    for so in "$d3d12_out"/x86_64-unix/*.so; do
        if otool -L "$so" | tail -n +3 | grep -v -E '^[[:space:]]*(/usr/lib/|/System/Library/)'; then
            echo "$so 链了系统以外的库" >&2
            exit 1
        fi
    done
    # DXIL → Metal 的翻译：在 Mac 上直接用 Metal 做探针里的三题（三角形、方块、计算），和真 Windows 的答案逐字比（没 Metal 设备退出 77，跳过）
    clang++ -std=c++17 -O1 -Wall -Wextra -Werror -fobjc-arc -I d3d12/dxil -o "$d3d12_out/test_shaders" d3d12/dxil/test_shaders.mm d3d12/dxil/dxil.cpp \
        -framework Metal -framework Foundation
    status=0
    "$d3d12_out/test_shaders" ../tools/d3d12-probe/answers/windows-2025.tsv || status=$?
    case $status in
        0) ;;
        77) echo "跳过 DXIL 着色器测试：这台机器没有 Metal 设备" ;;
        *) echo "DXIL 翻译的着色器和真 Windows 不一样" >&2; exit 1 ;;
    esac
    rm -rf "${d3d12_out:?}"
    echo "base/d3d12、base/media 两半都编过"
    # 解码器的 Mac 那一半：小视频每一幅和真 Windows 的摘要比，再把码流改坏了喂（带内存检查）
    ../tools/media-probe/native.sh
elif [ -n "${KEAINIE_BASE_REQUIRE_MINGW:-}" ]; then
    echo "没有 mingw-w64（brew install mingw-w64）" >&2
    exit 1
else
    echo "跳过编 base/d3d12：没装 mingw-w64"
fi
# 拼包、核对、选件的三套样包（不编东西，两秒）。以前只有发布那趟才跑，包里换了东西没人知道测试已经坏了
python3 -B test-release.py
if cargo deny --version >/dev/null 2>&1; then
    cargo deny --locked check
else
    echo "跳过 cargo deny：没装（cargo install --locked cargo-deny@0.22.3）"
fi
