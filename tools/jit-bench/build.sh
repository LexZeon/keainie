#!/bin/sh
# 编译 .NET JIT 基准（与平台无关的 IL），输出到 target/jit-bench/bin/Release/net10.0/jit-bench.dll（不进 git）。
# 要 .NET 10 SDK：DOTNET=<sdk 目录>/dotnet tools/jit-bench/build.sh
# 在 Wine 里用 Windows 版 .NET 运行时跑：keainie run <环境> <运行时目录>/dotnet.exe Z:<dll 的路径>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
"${DOTNET:-dotnet}" build "$here/jit-bench.csproj" -c Release --nologo -v q
