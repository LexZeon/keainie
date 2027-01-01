#!/bin/bash
# SPDX-License-Identifier: MIT
# D3D12 探针整套直接在 Mac 上跑（不用底座、不用起英特尔程序），和真 Windows 的答案比：tools/d3d12-probe/mac.sh [工作文件夹] [别的 base/d3d12 文件夹]
# 探针、我们 Windows 那一半（pe/）、Mac 那一半（unix/、dxil/）都编成 arm64 的，中间那一小块「Windows」在 mac/（假的窗口，别的照文档做）。
# 平常跑的是 ours.sh（真的 Windows 程序走底座）；这个更快，还能开着苹果的命令检查（CHECK=1）、内存检查（SANITIZE=address）、数据竞争检查（SANITIZE=thread）。
# WAYS=1 时照 ours.sh 换几种跑法各跑一遍；TIMES=n 时每种跑 n 遍。全对答 0。
set -u
here=$(cd "$(dirname "$0")" && pwd)
work=${1:-$here/../../target/d3d12-mac} source=${2:-$here/../../base/d3d12}
export KEAINIE_D3D12_SHADER_STORE=${KEAINIE_D3D12_SHADER_STORE-} # 不写进用户的着色器文件夹
gen="$work/gen"
mkdir -p "$gen" || exit 2
build() {
    headers=$(x86_64-w64-mingw32-g++ -print-sysroot-headers-suffix 2> /dev/null; echo '#include <d3d12.h>' | x86_64-w64-mingw32-g++ -x c++ -E - | sed -n 's/^# [0-9]* "\(.*\)\/d3d12\.h".*/\1/p' | head -1)
    [ -f "$headers/d3d12.h" ] || { echo "没找到 mingw-w64 的 d3d12.h"; exit 2; }
    for header in "$headers"/{d3d12,d3d12sdklayers,d3dcommon,d3d10,d3d10_1,d3d10sdklayers,d3d10misc,d3d10shader,d3d10effect,d3d10_1shader,d3d11,d3d11_1,d3d11_2,d3d11_3,d3d11_4,dcommon,d3d11sdklayers,dxgi,dxgi1_2,dxgi1_3,dxgi1_4,dxgi1_5,dxgi1_6,dxgicommon,dxgiformat,dxgitype}.h; do
        ln -sf "$header" "$gen/"
    done
    grep -hE '^#define (DXGI_(ERROR|STATUS)_|D3D1[0-2]_ERROR_)' "$headers/winerror.h" > "$gen/winerror-dxgi.h"
    sed -n 's/^ *\([A-Za-z0-9]*\) @\([0-9]*\)$/{ \2, "\1" },/p' "$source/pe/d3d12.def" > "$gen/ordinals.h"
    common=(-std=c++17 -fshort-wchar -mmacosx-version-min=15.0 -O1 -g -w -I"$here/mac" -I"$gen")
    [ -n "${SANITIZE:-}" ] && common+=("-fsanitize=$SANITIZE")
    printf '#include <windows.h>\n#include <d3d12.h>\n#include <dxgi1_6.h>\n' > "$gen/all.cpp"
    clang++ "${common[@]}" '-DSTDMETHODCALLTYPE=__attribute__((__stdcall__))' -E -P "$gen/all.cpp" -o "$gen/all.i" || exit 2
    # 哪个 dll 要哪些接口的桩：和 build.sh 用的是同一行
    stubs() { eval "$(sed -n -e ':join' -e '/\\$/{N;s/\\\n//;b join' -e '}' -e "/stubs.py.*stubs-$1\\.h/p" "$source/build.sh" | sed "s|\"\\\$here/|\"$source/|")"; }
    stubs dxgi || exit 2
    stubs d3d12 || exit 2
    [ -s "$gen/stubs-d3d12.h" ] && [ -s "$gen/stubs-dxgi.h" ] || { echo "桩没生成出来"; exit 2; }
    clang++ "${common[@]}" -fobjc-arc -dynamiclib -install_name @rpath/win.dylib -o "$work/win.dylib" "$here/mac/win.mm" -framework QuartzCore -framework Foundation || exit 2
    translator=$(cat "$source"/dxil/*.cpp "$source"/dxil/*.h "$source/unix/store.h" | shasum -a 256 | cut -c1-16) # 和 build.sh 一样：开着存盘跑也不会读到别的版本翻的
    building=()
    for dll in dxgi d3d12; do
        exports=()
        while read -r name; do exports+=("-Wl,-exported_symbol,_$name"); done < <(sed -n '/^EXPORTS/,$s/^ *\([A-Za-z0-9]*\).*/\1/p' "$source/pe/$dll.def" | grep -v EXPORTS)
        (
            flags=("${common[@]}" -fno-exceptions -fno-rtti -fno-c++-static-destructors)
            clang++ "${flags[@]}" -c -o "$work/$dll-pe.o" "$source/pe/$dll.cpp" &&
                clang++ "${flags[@]}" -c -o "$work/$dll-start.o" "$here/mac/dll.cpp" &&
                clang++ "${flags[@]}" -fexceptions -fno-short-wchar -fobjc-arc -I"$source/unix" "-DKeainiePipeline=KeainiePipeline_$dll" "-DKeainieRoot=KeainieRoot_$dll" "-DKeainieQueryHeap=KeainieQueryHeap_$dll" "-DKeainieWindow=KeainieWindow_$dll" "-DKeainieTypedViews=KeainieTypedViews_$dll" "-DKEAINIE_TRANSLATOR=\"$translator\"" \
                    -c -o "$work/$dll-unix.o" "$source/unix/gpu.mm" &&
                { [ -f "$work/dxil-$dll.o" ] && rm "$work/dxil-$dll.o"; clang++ "${flags[@]}" -fexceptions -fno-short-wchar -c -o "$work/dxil-$dll.o" "$source/dxil/dxil.cpp"; } &&
                clang++ "${common[@]}" -dynamiclib -install_name "@rpath/$dll.dylib" "${exports[@]}" -o "$work/$dll.dylib" "$work/$dll-pe.o" "$work/$dll-start.o" "$work/$dll-unix.o" "$work/dxil-$dll.o" "$work/win.dylib" \
                    -framework Metal -framework QuartzCore -framework IOSurface -framework Foundation
        ) &
        building+=($!)
    done
    clang++ "${common[@]}" -c -o "$work/probe.o" "$here/probe.cpp" &
    building+=($!)
    for one in "${building[@]}"; do wait "$one" || exit 2; done
    clang++ "${common[@]}" -Wl,-rpath,@executable_path -o "$work/probe" "$work/probe.o" "$work/win.dylib" "$work/dxgi.dylib" "$work/d3d12.dylib" || exit 2
}
[ "${KEAINIE_RUN_ONLY:-}" = 1 ] || build # 只编、只跑：break.py 用（一起编、排着队跑）
[ "${KEAINIE_BUILD_ONLY:-}" = 1 ] && exit 0
# 这几行只有真的 Windows 程序才答得出来：改机器码看钩子套不套（swap_hook，写的是英特尔的机器码）、按序号导出的
only_windows='swap_hook|swap_hook_make|ordinals'
[ -n "${CHECK:-}" ] && only_windows="$only_windows|freed_memory|freed_layers" # 检查层自己多抓着对象，还不还内存看不出来
# 没开命令检查时，让苹果的运行库说一声哪些对象进了没有池子的线程（环境变量是苹果公开的，man 不写，`OBJC_HELP=1` 列得出）：那种对象线程不退出就不还
watch=(env ${CHECK:+MTL_DEBUG_LAYER=1 MTL_DEBUG_LAYER_ERROR_MODE=nslog})
[ -n "${CHECK:-}" ] || watch=(env OBJC_DEBUG_MISSING_POOLS=YES)
run() { (cd "$work" && "${watch[@]}" timeout "${LIMIT:-120}" ./probe 2> "$work/stderr$1.txt" > "$work/ours$1.tsv") || echo "没跑完（退出 $?）：stderr$1.txt"; }
rm -f "$work"/ours*.tsv
bad=0
for ((turn = 0; turn < ${TIMES:-1}; turn++)); do
    run ''
    if [ "${WAYS:-}" = 1 ]; then
        for how in CONCURRENT=0 CONCURRENT=2 ENCODERS=4 ENCODE_BYTES=0 TIDY=0 TICK_BLOCK=64; do
            export "KEAINIE_D3D12_$how"
            run "-$how"
            unset "KEAINIE_D3D12_${how%%=*}"
        done
    fi
    [ "$turn" = 0 ] && grep -a '没做' "$work/stderr.txt"
    # 凡不是我们自己打的，都是它说的（格式不定，别按字眼挑）：一句话可能分几行，时间、进程号、地址抹掉再数。
    # 知道的一样先放过：BGRA8 的纹理缓冲从着色器写，苹果的表里只许读，用着对（BACKLOG 的 B127）
    if [ -n "${CHECK:-}" ] && grep -hv '^keainie-\|Validation Enabled\|New Texture With Descriptor Validation\|^texture buffer with pixel format (MTLPixelFormatBGRA8Unorm) cannot be written to' "$work"/stderr*.txt | sed -E 's/^[0-9-]+ [0-9:.]+ [a-z]+\[[0-9:]+\] //; s/0x[0-9a-f]+/0x…/g' | sort | uniq -c | sort -rn | grep .; then
        echo "苹果的命令检查有话说（全文在 stderr*.txt）"
        bad=1
    fi
    "$here/judge.sh" "$work" "$only_windows" || bad=1
done
# 翻译器少报了着色语言的版本：退到 3.1 编得过，答案也对，只是慢，不查就没人知道
if grep -ah '少报了版本' "$work"/stderr*.txt | cut -c1-300 | sort -u | grep .; then bad=1; fi
# 漏了池子的（v5-91：每条命令缓冲漏一个 NSData，玩得越久占得越多，答案全对）。剩下这几样是苹果自己的线程放的，个数不跟着画的多少涨
if grep -ah 'MISSING POOLS' "$work"/stderr*.txt | sed -E 's/.*of class ([^ ]+) autoreleased.*/没有池子的线程上漏了 \1/' |
    grep -vE '(Device|__NSArrayI_Transfer|__NSDictionaryM|CAMetalLayer)$|FPMTL' | sort | uniq -c | sort -rn | head -5 | grep .; then bad=1; fi
exit $bad
