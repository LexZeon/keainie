# 已有 C 盘，另开一个进程要多久

2026-12-27，B210，[ADR 0373](../adr/0373-coldstart.md)。同机交替 60 对，**空程序少等 54 毫秒，窗口少等 57 毫秒，.NET 控制台少等 65 毫秒**。
时间是两组中位数之差，包含退出。最明显的变化是装载器两次问时区只需查一遍全年，第一次查还能和装库同时做。

| 程序 | 全程中位数 ms，旧 → 新 | 降幅 | 配对省时中位数 ms | 新更快 | P90 ms，旧 → 新 | Mac 映像数，旧 → 新 |
|---|---:|---:|---:|---:|---:|---:|
| 空程序 | 121.201 → 67.483 | 44.32% | 52.910 | 60/60 | 134.505 → 73.672 | 48 → 46 |
| user32 窗口 | 172.982 → 115.880 | 33.01% | 56.300 | 60/60 | 193.676 → 129.980 | 508 → 508 |
| .NET 控制台 | 554.087 → 489.146 | 11.72% | 63.166 | 58/60 | 593.039 → 525.761 | 517 → 515 |

沿用[新盘研究](firstopen.md)的再开口径。工作树基线 `b25b9cb6` 和本次改动，x86_64 release、Rosetta、同一份 rt，单显示器、无头。
[脚本](../../tools/base-bench/coldstart.py)每批建一张临时盘，两版各热身后，每种程序十对，奇数轮旧新、偶数轮新旧，共六批。
每次起新进程，从 Popen 前到 wait 返回，用单调钟。标准输入接空设备，输出写文件。没有清系统缓存、测首次安装或真屏首帧。
空程序是 [bench.c](../../tools/base-bench/bench.c) 的 start，窗口是 [firstopen.c](../../tools/base-bench/firstopen.c) 创建、显示、检查、更新和销毁窗口。
.NET 是 Wine Mono 编的 x64 控制台，只写一行 ready。360 次全程都核对退出码 0 和输出。P90 取从小到大第 54 个。

每批另外跑一对开分段和 dyld 记录，按本进程号筛选。下表各段是这六次的中位数，含日志开销，不应加起来当全程。
库数按不同绝对路径（底座旁的按文件名）算，包含主程序，不含 Windows PE；六批都逐项检查新版没有旧版以外的映像。
按仓库原看守的 dyld 行数，分别为 48 → 46、666 → 666、673 → 671。后两组有 158、156 行是转为延迟载入的状态消息。

## 空程序

| 步骤 | 旧 ms | 新 ms |
|---|---:|---:|
| 创建进程到进入底座 | 11.111 | 11.575 |
| 命令行与路径 | 0.520 | 0.584 |
| 程序头、句柄与桌面 | 0.582 | 0.597 |
| 运行时指纹 | 1.368 | 1.841 |
| 盘符与目录 | 0.175 | 0.209 |
| 程序集 | 0.157 | 0.170 |
| 附件 | 0.138 | 0.146 |
| 框架 | 0.081 | 0.084 |
| 字体链接 | 0.156 | 0.160 |
| 机器与环境信息 | 0.151 | 0.163 |
| 取种子 | 0.114 | 0.113 |
| 种子交接 | 0.054 | 0.053 |
| 接注册表和启动参数 | 0.325 | 0.314 |
| 映射 ntdll | 0.903 | 0.966 |
| 主程序、调用表与线程 | 4.522 | 4.609 |
| 装载器、程序到退出请求 | 94.665 | 42.110 |
| 底座收尾 | 0.100 | 0.103 |
| 进程退出到父进程收回 | 4.537 | 4.450 |
| 全程（关诊断，60 次） | 121.201 | 67.483 |

## user32 窗口

| 步骤 | 旧 ms | 新 ms |
|---|---:|---:|
| 创建进程到进入底座 | 11.648 | 11.566 |
| 命令行与路径 | 0.559 | 0.534 |
| 程序头、句柄与桌面 | 0.641 | 0.591 |
| 运行时指纹 | 1.488 | 1.695 |
| 盘符与目录 | 0.190 | 0.221 |
| 程序集 | 0.162 | 0.174 |
| 附件 | 0.147 | 0.146 |
| 框架 | 0.081 | 0.087 |
| 字体链接 | 0.163 | 0.163 |
| 机器与环境信息 | 0.166 | 0.166 |
| 取种子 | 0.116 | 0.117 |
| 种子交接 | 0.057 | 0.056 |
| 接注册表和启动参数 | 0.301 | 0.325 |
| 映射 ntdll | 0.963 | 1.120 |
| 主程序、调用表与线程 | 4.455 | 4.518 |
| 装载器、程序到退出请求 | 152.130 | 97.286 |
| 底座收尾 | 0.110 | 0.100 |
| 进程退出到父进程收回 | 6.033 | 5.828 |
| 全程（关诊断，60 次） | 172.982 | 115.880 |

## .NET 控制台

| 步骤 | 旧 ms | 新 ms |
|---|---:|---:|
| 创建进程到进入底座 | 11.752 | 11.668 |
| 命令行与路径 | 0.540 | 0.595 |
| 程序头、句柄与桌面 | 0.576 | 0.599 |
| 运行时指纹 | 1.447 | 1.453 |
| 盘符与目录 | 0.178 | 0.193 |
| 程序集 | 0.161 | 0.175 |
| 附件 | 0.147 | 0.157 |
| 框架 | 0.086 | 0.087 |
| 字体链接 | 0.162 | 0.157 |
| 机器与环境信息 | 0.158 | 0.154 |
| 取种子 | 0.114 | 0.108 |
| 种子交接 | 0.054 | 0.055 |
| 接注册表和启动参数 | 0.306 | 0.335 |
| 映射 ntdll | 0.980 | 1.014 |
| 主程序、调用表与线程 | 4.421 | 4.421 |
| 装载器、程序到退出请求 | 540.707 | 489.668 |
| 底座收尾 | 0.116 | 0.104 |
| 进程退出到父进程收回 | 13.200 | 13.166 |
| 全程（关诊断，60 次） | 554.087 | 489.146 |

## 空程序的 48 份从哪里来

按进程号取 `DYLD_PRINT_LIBRARIES=1`，用 `otool -L` 看自己编出文件的直接依赖，用 `nm -u` 查自己引用的符号。
再用 `clang -arch x86_64` 编只有 `return 0` 的 main，用 `rustc -O --target x86_64-apple-darwin` 编空 main。
两份都只直接链接 libSystem，各有 45 条，去掉程序自身后相同的 44 条也都在旧底座里。逐条归属如下，省去 .dylib 后缀。

| 数 | 映像 | 为什么保留或能去掉 |
|---:|---|---|
| 1 | keainie-base | 进程本身，保留低地址的壳 |
| 1 | libbase_host | 宿主，和壳分开才有 Rosetta 预翻译，见 [ADR 0246](../adr/0246-base-code-in-a-dylib.md) |
| 1 | libSystem.B | 两个最小程序唯一的直接依赖 |
| 4 | libc++abi、libobjc.A、libRosetta、libc++.1 | 两个最小进程也有，宿主另有对 Objective-C 的直接引用 |
| 12 | libcache、libcommonCrypto、libcompiler_rt、libcopyfile、libcorecrypto、libdispatch、libdyld、libkeymgr、libmacho、libquarantine、libremovefile、libunwind | 两个对照都带的 /usr/lib/system 项，底座不能逐个决定 |
| 1 | libxpc | 同上 |
| 26 | libsystem_ 开头的 asl、blocks、c、collections、configuration、containermanager、coreservices、darwin、darwindirectory、dnssd、eligibility、featureflags、info、m、malloc、networkextension、notify、sandbox、sanitizers、secinit、kernel、platform、pthread、symptoms、trace、trial | 同上 |
| 2 | libiconv.2、libcharset.1 | 对照都没有，旧壳、旧宿主链接了前者，却都没有引用它的符号 |

壳和宿主都用 `-dead_strip_dylibs` 后，`otool -L` 显示壳只余 libSystem，宿主只余 libobjc 和 libSystem。
空程序的 46 份就是对照的 44 份加壳和宿主。这只说明这套构建下的来源，不能推出任何 Mac 都有同一个下限。
user32 和 .NET 后面仍有别的依赖引入转码库。

## 怎么挑三步

旧 release 另编 `--features trace`，按线程配对同一调用的进出（时间戳整毫秒）。三种程序都在进装载器以后花时最多。
把这一段拆开，选三种程序共有的两次长等待，和 .NET 里第一次带进一大批 Mac 库的调用。
全程统计只用不开 trace 的正式版。第一次翻译、取样和日志都影响追踪，不能把这些数字直接当成节省量。

1. `NtQuerySystemInformation` 第 102 类要动态时区。底座每年逐日查，遇到变化再二分到秒。
   现在把这份工作和映射、装库同时做，不动找换钟时刻的算法。若先问，问的人会等结果。
2. `NtCreateKey` 打开 TimeZoneInformation 时又查全年。现在只在首次取样开始的一秒内复用，年份、时区名、
   当下偏差、夏令时标志有一项变了就重算。长程序之后的询问照旧。窗口里的字体度量也贵，旧版一次跟踪首次 28 ms，本轮没改字体。
3. .NET 载入 Mono 时，`NtQueryVirtualMemory` 第 1000 类找 unix 库。先把替身 ntdll.so 的 NFC 合成改到非 ASCII 才装框架。
   单做这一步，.NET 还是 673 行，跟踪可见 libgnutls 之后也出现了 Security 和 CoreFoundation。
   再按加载命令选择替身，这条路径无需 winemac.so 和 win32u.so，降到 671 行。没有改 Mono、运行时或任何加密功能。
   单看这一项没有证据能把全程缩短归给少装两份库。

剔除转码依赖前也跑过六批各十对。空程序 124.605 → 69.276 ms，窗口 179.552 → 119.331 ms，.NET 570.149 → 498.372 ms。
这两轮连旧版也不同，不能用跨轮的差值算转码库省了几毫秒。

### 拆开装载器这一段

第一次找热点时，.NET 第一次装入外部 unix 库的调用用了 502 ms，热身后没有重现。
另用两版 trace 各热身一次，再按新旧、旧新、新旧各跑三次。下表给调用本身的中位数。
0 表示进出落在同一个整毫秒刻度。时区第一次问只量还要等多久，早先在线程里已经做掉的工作不在内。

| 追踪点 | 空程序 ms，旧 → 新 | user32 ms，旧 → 新 | .NET ms，旧 → 新 |
|---|---:|---:|---:|
| 第 102 类动态时区 | 35 → 14 | 35 → 11 | 34 → 2 |
| 建或开 TimeZoneInformation | 35 → 0 | 34 → 0 | 33 → 1 |
| 第 1000 类装第一份外部 unix 库 | — | — | 5 → 2 |
| 第一次 NtGdiGetTextMetricsW | — | 25 → 24 | — |

热身后窗口的字体度量比 .NET 这次装库贵。其余时间还包括 Mono 初始化和程序执行。
本次没有进一步拆 Mono，也没有证据说首次翻译开销已经消失。最后单独核对了路径差集，末列为新增。

```text
bench 48 46 ['/usr/lib/libcharset.1.dylib', '/usr/lib/libiconv.2.dylib'] []
win 508 508 [] []
line 517 515 ['win32u.so', 'winemac.so'] []
```

## 核对与限制

- 在 base 工作区跑 `cargo fmt --all --check` 和两架构 `cargo clippy -j 3 --all-targets --target <架构>-apple-darwin -- -D warnings`。
  另用 rustfmt 核对单独编译的替身。base-host 的时区 3/3，另以 TZ 指定纽约、伦敦、悉尼、加尔各答各过一遍，
  base-nt 的时区 6/6。unix_libraries 常规单元在 x86_64 过 5 个，aarch64 过 4 个，集成测试各 3/3。
  包含时区跨年、偏差相同但名称不同、夏令时标志变化、到期重算的复用判断，以及仅点名、平面查找、NFC 合成和替身回调。
- 单独点名原本忽略的运行时导入测试，rt 缺 winecoreaudio.so，初次报 `No such file or directory (os error 2)`。
  在 target-cx 建临时链接目录，用本树 wine/build/dlls/winecoreaudio.drv/winecoreaudio.so 补这一份后通过。
  只检查其导入，不加载音频驱动。未改 rt，没核对仓库脚本用的外部 k6。
- 沙盒原文为 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`。
  没测进程间传句柄、显卡、真窗口或音频。沙盒外应重跑同样的无头测量，特别是本机时区扫描的耗时，不能把这里的降幅外推。
  另需用真实程序核对动态找替身的情况。首次启动多一条短线程，未到时区查询就退出的程序可能白做一遍扫描。

## 怎么复测

在根目录开始。基线取 `b25b9cb6`，分别在改前和改后编同一个 release。每次保留单独的目录，
包括同次编出的 `libbase_host.dylib` 和替身。两次都用同一份 rt。下面的 old 在改后改成 new。
如果 target 里还编过其他特性的版本，按编译输出选择这次的 OUT_DIR。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
export TMPDIR="$CARGO_TARGET_DIR"
(cd base && cargo build -j 3 --release --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
dest="$CARGO_TARGET_DIR/old"
mkdir -p "$dest"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$dest/"
```

只编一次题。用 rt 随附的 Wine Mono 编译器，编译用的家和计时的家分开。

```sh
root=$PWD
nt="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
old="$CARGO_TARGET_DIR/old/keainie-base"
new="$CARGO_TARGET_DIR/new/keainie-base"
mkdir -p "$CARGO_TARGET_DIR/cases"
cd "$CARGO_TARGET_DIR/cases"
x86_64-w64-mingw32-gcc -O2 -static "$root/tools/base-bench/bench.c" -o bench.exe -lntdll
x86_64-w64-mingw32-gcc -O2 -static -mwindows "$root/tools/base-bench/firstopen.c" -o win.exe -luser32
echo 'class Start { static void Main() { System.Console.WriteLine("ready"); } }' >line.cs
(
  set -e
  unset KEAINIE_BASE_HOME
  export KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/build.XXXXXXXX")
  trap 'rm -rf "$KEAINIE_HOME"' EXIT
  "$old" --ntdll-start "$nt" "$PWD/bench.exe" start </dev/null
  "$old" --ntdll-start "$nt" "$KEAINIE_BASE_RT"/share/wine/mono/*/lib/mono/4.5/mcs.exe -platform:x64 line.cs </dev/null
)
for i in 1 2 3 4 5 6; do
  python3 -I "$root/tools/base-bench/coldstart.py" "$old" "$new" "$nt" 10 >"batch$i.tsv" || break
done
python3 -I - <<'PY'
from collections import defaultdict
from statistics import median
values = defaultdict(list)
for n in range(1, 7):
    with open(f'batch{n}.tsv') as batch:
        for row in batch:
            case, side, step, value = row.split()
            values[case, side, step].append(float(value))
for key, group in values.items():
    print(*key, len(group), '%.3f' % median(group))
PY
```
