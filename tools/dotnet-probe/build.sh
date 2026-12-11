#!/bin/zsh
# 用 Wine 里 Mono 自带的 C# 编译器编译探针（编译本身也是一次 .NET 程序测试）。
# 用法：tools/dotnet-probe/build.sh <wine 路径> <环境的 prefix 目录>
# 输出：target/dotnet-probe/dotnet-probe.exe（AnyCPU，在 64 位 Wine 里按 64 位运行）
set -eu
wine=$1; export WINEPREFIX=$2
here=${0:A:h}; root=${here:h:h}
mono_dir=$(ls -d "${wine:h:h}"/share/wine/mono/wine-mono-* | tail -1)
out=$root/target/dotnet-probe; mkdir -p "$out"
WINEDEBUG=-all "$wine" "$mono_dir/lib/mono/4.5/csc.exe" -nologo -out:"$out/dotnet-probe.exe" "$here/Probe.cs"
ls -l "$out/dotnet-probe.exe"
