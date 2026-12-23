#!/bin/bash
# SPDX-License-Identifier: MIT
# 编 Keainie 自己写的 D3D12 → Metal（里程碑 M7b）：build.sh <放哪>
#   <放哪>/x86_64-windows/dxgi.dll、d3d12.dll    Windows 那一半（mingw-w64，静态带运行库，不带时间戳）
#   <放哪>/x86_64-unix/dxgi.so、d3d12.so         Mac 那一半（同一份 unix/gpu.mm 加着色器翻译 dxil/ 编两份，只链系统的库）
# 摆法和 Wine 放 dll 的一样：底座看到 dll 在 x86_64-windows 里，就到旁边的 x86_64-unix 找同名的 .so（unix_libraries.rs）。
# 没做到的 COM 方法的桩在这里现生成（stubs.py 读 mingw-w64 头文件预处理后的样子），不进 git。
set -euo pipefail
out=${1:?放哪}
here=$(cd "$(dirname "$0")" && pwd)
gen="$out/gen"
mkdir -p "$out/x86_64-windows" "$out/x86_64-unix" "$gen"
printf '#include <windows.h>\n#include <d3d12.h>\n#include <dxgi1_6.h>\n' > "$gen/all.cpp"
x86_64-w64-mingw32-g++ -std=c++17 -E -P "$gen/all.cpp" -o "$gen/all.i"
python3 -I "$here/stubs.py" "$gen/all.i" IDXGIFactory7 IDXGIAdapter4 IDXGIOutput6 > "$gen/stubs-dxgi.h"
python3 -I "$here/stubs.py" "$gen/all.i" ID3D12Device10 ID3D12CommandQueue ID3D12CommandAllocator ID3D12GraphicsCommandList7 ID3D12Fence1 \
    ID3D12Resource2 ID3D12Heap1 ID3D12DescriptorHeap ID3D12RootSignature ID3D12PipelineState ID3D12CommandSignature ID3D12QueryHeap ID3D10Blob IDXGISwapChain4 > "$gen/stubs-d3d12.h"
# 着色器翻译器的摘要：存在盘上的翻译结果按它分文件（unix/store.h），翻译器一变，旧的就不用了
translator=$(cat "$here/dxil/dxil.cpp" "$here/dxil/dxil.h" "$here/unix/store.h" | shasum -a 256 | cut -c1-16)
# --disable-auto-image-base：不然链接器拿输出文件的路径算默认装载地址，同一份源码换个文件夹编出来就不一样
# -fno-weak：每个 dll 只有一份源码，类里的方法用不着「几份合成一份」的节。放在那种节里又带 ms_hook_prologue 的，汇编器把标号前的填充
# 算两遍，虚表里的地址全偏 0x20（GCC 16.2.0、binutils 2.47；check_dll.py 查的就是这个）
# shellcheck disable=SC2054 # -Wl, 后面的逗号是给链接器的参数，不是数组分隔
flags=(-std=c++17 -O2 -Wall -Wextra -Werror -Wno-unused-parameter -Wno-missing-field-initializers -fno-exceptions -fno-rtti -fno-weak
    -shared -static -Wl,--strip-debug -Wl,--no-insert-timestamp -Wl,--disable-auto-image-base -Wl,--enable-stdcall-fixup -I"$gen")
for dll in dxgi d3d12; do
    x86_64-w64-mingw32-g++ "${flags[@]}" -o "$out/x86_64-windows/$dll.dll" "$here/pe/$dll.cpp" "$here/pe/$dll.def" -lntdll -luuid
    # Wine（默认运行时）只给带「内置」记号的 dll 装旁边的 unix 库：记号是 DOS 头后面那段小程序的位置上写一行字（DXMT 的 dll 也是这样）。
    # 那段小程序只在 DOS 下才跑，真 Windows 和底座都不看它
    python3 -I - "$out/x86_64-windows/$dll.dll" <<'MARK'
import struct, sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
pe = struct.unpack_from("<I", data, 0x3C)[0]
mark = b"Wine builtin DLL\0"
assert data[:2] == b"MZ" and pe >= 0x40 + len(mark), "DOS 头后面放不下记号"
data[0x40:pe] = mark + bytes(pe - 0x40 - len(mark))
open(path, "wb").write(data)
MARK
    python3 -I "$here/check_dll.py" "$out/x86_64-windows/$dll.dll"
    # -fno-c++-static-destructors：全局的表活到进程结束。程序没等显卡做完就退出时，编命令的线程还在查它们，析构了就崩（v5-70 审查员量的，6 次崩 6 次）
    # 两份 .so 同一份代码，会装进同一个进程：Objective-C 的类名要各自不同，不然系统认成同一个类（-DKeainiePipeline=…）
    clang++ -std=c++17 -arch x86_64 -O2 -Wall -Wextra -Werror -fobjc-arc -fno-c++-static-destructors -dynamiclib -mmacosx-version-min=15.0 "-DKeainiePipeline=KeainiePipeline_$dll" "-DKeainieRoot=KeainieRoot_$dll" "-DKeainieQueryHeap=KeainieQueryHeap_$dll" "-DKeainieWindow=KeainieWindow_$dll" "-DKeainieTypedViews=KeainieTypedViews_$dll" "-DKEAINIE_TRANSLATOR=\"$translator\"" \
        -install_name "@rpath/keainie-$dll.so" -o "$out/x86_64-unix/$dll.so" "$here/unix/gpu.mm" "$here/dxil/dxil.cpp" -framework Metal -framework QuartzCore -framework Foundation
done
ls -l "$out/x86_64-windows" "$out/x86_64-unix"
