# 开键前选 32 位注册表视图（B137⑤，2026-12-28）

## 依据和范围

[ADR 0319](../adr/0319-32-bit-programs.md) 的两种视图共用一棵树。哪些路径要加、移走或挪动 Wow6432Node，
按 Server 2025 的 wowreg [64 位卷](../../tools/nt-answers/wowreg/windows-2025.tsv)和
[32 位卷](../../tools/nt-answers/wowreg32/windows-2025.tsv)核对。两份卷子里 LM 和 CU 的 82 行逐行相同。
从父键接着开、处理重复反斜杠，见 [wowmark](../../tools/nt-answers/wowmark32/windows-2025.tsv) 和[父键视图](registry-parent-view.md)。

[按路径开键](key-open.md)量的是查树。这次往前一步，量宿主读完名字和父键路径以后，
[选视图](../../base/crates/nt/src/registry/view.rs)要花多久。32 位程序和指定 KEY_WOW64_32KEY 的调用会走这里。
例子是安装器写 Run 子键要分两份，读 Fonts 却要共用同一份。

- 45 个共享位置里，42 个以 Microsoft 开头。现在按前缀分四组，每组只核对一次前缀，再按完整的段比后面的名字。
  建种子时从同一张表展开链接。保留链接次序和大小写。
- 没给父键时直接借用原路径。拆出的前 12 段用栈上的切片，超过 12 段把整张表放到堆上。键名仍是原来的 UTF-16。
  需要拼候选路径时预留加一个节点的空间，逐段复制。最后仍按原来的键名比较决定是否换路径。
- 没改视图标志、父键句柄、读写权限、链接解析或落盘格式。父键和相对名字都不空时仍会拼接，未测分配次数和内存峰值。

## 单次选视图

[计时题](../../base/crates/nt/examples/key_view.rs)用同一份 Rust 源码，旧版 8ce5bfc81，新版只换 view.rs。
本机 x86_64-apple-darwin release，单线程，每组先核对返回的完整路径或原样打开，再预热 128 次，计时 50000 次，含释放结果。
两批各八对，每对各起一个新旧进程，第一批奇数对先旧、偶数对先新，第二批反过来。表中是每批每次的中位耗时，单位纳秒。
降幅按各自一批新旧中位数计算。

| 题名 | 第一批旧 → 新 | 第二批旧 → 新 | 测的路径 |
| --- | ---: | ---: | --- |
| run | 2995.98 → 546.41 | 3061.32 → 556.74 | CurrentVersion 下 Run 的子键 |
| fonts | 2318.70 → 490.10 | 2373.11 → 493.43 | 共用的 Fonts |
| node_fonts | 2328.06 → 483.60 | 2347.14 → 485.58 | 从 Wow6432Node 转回 Fonts |
| user | 643.80 → 33.03 | 662.58 → 33.08 | 用户的 Software |
| classes | 1061.09 → 171.73 | 1081.55 → 170.99 | 从机器根开到 Classes 下的 CLSID |
| low | 3089.01 → 333.75 | 3107.62 → 331.97 | 从 Wow6432Node 再开 Microsoft |
| high | 1877.99 → 126.54 | 1882.92 → 126.12 | 从另一边的 Microsoft 打开 Windows 下的 CurrentVersion |
| explicit64 | 3.93 → 3.97 | 4.00 → 3.97 | 显式选 64 位，直接返回 |

前七组各 16 对里新版都更快。Run 耗时少 81.76%、81.81%，Fonts 少 78.86%、79.21%。
显式选 64 位两批方向不同，相差不超过 0.04 纳秒。没有计入读参数、查树、登记句柄和追账，没有量实际软件启动。

## 核对结果

- 改前、改后 aarch64 的 registry::view 各 9 项通过。新增两项覆盖 45 对共享链接本身和下层、末段多一个字、
  node_fonts、node_classes、node_classes_prog、重复分隔符和超过 12 段的中文路径。
- 另在 aarch64 临时把旧算法放在同一测试里比，46 对链接逐字同序。取链接两端和另四条路径，变换大小写、分隔符和后缀，
  包含末尾单独一个 UTF-16 高代理单元。6144 次 narrow 和 98304 次 look 的结果完全相同。后者包含完整和相对路径、
  两种默认视图和四种标志组合。这里只核对与旧版一致。临时对照代码已撤。

两种架构的 NT 相关测试各过 127 项，宿主 aarch64 过 72 项，x86_64 过 73 项。另跑 key_views 各 1 项，
同进程先后按 64 位、32 位传参，各对 47 个结果，还测了父键删后重建。key_watches 各 12 项通过。
指定本目录 rt 补跑两项运行时注册测试，两架构都答
`Count { files: 409, scripts: 545, failed: 0, folders: [] }`，种子都是 2444622 字节。
核对同一 CLSID 在两边的路径、共用的文件类型图标和替换测试副本后的类登记。没有改 rt。

没跑 400 线程、无关的手工计时和需要读工作目录外字体的测试。未实际启动 Windows 程序，
没有重跑 PE 小题、跨进程复制或安装器，也没解决[父键记号](registry-parent-view.md)的余项。

## 沙盒外复测

在有 rt、night-tools、两种 MinGW 和 timeout 的验收副本根运行。各题单独运行，每题同时比两种位数。
按 small.txt 的 64、32 位下限核对，wowreg 是 226、300，wowmark 是 326、293，reglink 各 46，dupkey 各 5。
小题脚本给出细账目录，检查后另清。实测计时只要运行下方的发布版示例，重现旧版时在 8ce5bfc81 放入同一份 key_view.rs 再编。

~~~bash
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/key-view.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
cd base
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo test --offline --locked -j 3 --target "$target" -p base-nt --lib -- --test-threads=1 registry:: registrar:: system_keys:: seed:: names::tests:: security::
  cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- --test-threads=1 calls::keys::tests:: runtime_registry:: hive::tests:: --skip one_of_many_goes_on_with_what_was_left
  cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- --ignored --test-threads=1 --nocapture runtime_registry::tests::the_runtime_registers_its_classes runtime_registry::tests::a_replaced_dll_brings_its_new_classes
  cargo test --offline --locked -j 3 --target "$target" -p base-host --test key_views --test key_watches -- --test-threads=1
done
cargo run --offline --locked -j 3 --release --target x86_64-apple-darwin -p base-nt --example key_view
)
for probe in wowreg.c wowmark.c reglink.c dupkey.c; do bash night-tools/small.sh "$probe"; done
)
~~~
