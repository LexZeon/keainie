#!/bin/bash
# SPDX-License-Identifier: MIT
# 编 Keainie 自己写的 H.264、AAC 解码器：build.sh <放哪> [aac：只编 AAC 的]，摆法和 base/d3d12/build.sh 一样（两边放同一个文件夹，一起随 App 走）
#   <放哪>/x86_64-windows/{msmpeg2vdec,msauddecmft}.dll   Windows 那一半（mingw-w64，静态带运行库，不带时间戳）
#   <放哪>/i386-windows/msauddecmft.dll                   给 32 位程序的那一份；H.264 的还没有
#   <放哪>/x86_64-unix/{msmpeg2vdec,msauddecmft}.so       Mac 那一半（只链系统的库），两种位数的程序都用它
set -euo pipefail
out=${1:?放哪}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out/x86_64-windows" "$out/i386-windows" "$out/x86_64-unix"
# 各个开关为什么要，见 base/d3d12/build.sh
# shellcheck disable=SC2054 # -Wl, 后面的逗号是给链接器的参数，不是数组分隔
flags=(-std=c++17 -O2 -Wall -Wextra -Werror -Wno-unused-parameter -Wno-missing-field-initializers -Wno-non-virtual-dtor -fno-exceptions -fno-rtti -fno-weak
    -shared -static -Wl,--strip-debug -Wl,--no-insert-timestamp -Wl,--disable-auto-image-base -Wl,--enable-stdcall-fixup)
if [ "${2:-}" != aac ]; then
    dll=$out/x86_64-windows/msmpeg2vdec.dll
    x86_64-w64-mingw32-g++ "${flags[@]}" -o "$dll" "$here/pe/msmpeg2vdec.cpp" "$here/pe/msmpeg2vdec.def" -lmfplat -lmfuuid -lole32 -lntdll -luuid -lstrmiids -lwmcodecdspuuid
    python3 -I "$here/../d3d12/mark_builtin.py" "$dll"
    python3 -I "$here/../d3d12/check_dll.py" "$dll"
    clang++ -std=c++17 -arch x86_64 -O2 -Wall -Wextra -Werror -fobjc-arc -fno-c++-static-destructors -dynamiclib -mmacosx-version-min=15.0 \
        -install_name "@rpath/keainie-msmpeg2vdec.so" -o "$out/x86_64-unix/msmpeg2vdec.so" "$here/unix/decode.mm" -framework VideoToolbox -framework CoreMedia -framework CoreVideo -framework Foundation
fi

for kind in x86_64:x86_64-windows: i686:i386-windows:-msse2,-mfpmath=sse; do # 32 位的默认用 x87 算小数，慢
    IFS=: read -r compiler folder extra <<< "$kind"
    sound=$out/$folder/msauddecmft.dll
    # shellcheck disable=SC2086 # 要它拆成几个参数
    "$compiler-w64-mingw32-g++" "${flags[@]}" ${extra//,/ } -o "$sound" "$here/pe/msauddecmft.cpp" "$here/pe/msauddecmft.def" -lmfplat -lmfuuid -lole32 -lntdll -luuid -lwmcodecdspuuid
    python3 -I "$here/../d3d12/mark_builtin.py" "$sound"
done
python3 -I "$here/../d3d12/check_dll.py" "$out/x86_64-windows/msauddecmft.dll" # 只会查 64 位的
clang++ -std=c++17 -arch x86_64 -O2 -Wall -Wextra -Werror -fno-c++-static-destructors -dynamiclib -mmacosx-version-min=15.0 \
    -install_name "@rpath/keainie-msauddecmft.so" -o "$out/x86_64-unix/msauddecmft.so" "$here/unix/aac.cpp" -framework AudioToolbox -framework CoreFoundation
ls -l "$out"/*/{msmpeg2vdec,msauddecmft}.* 2> /dev/null || true # 只编 AAC 的时候没有 H.264 那两个
