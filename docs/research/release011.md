# 底座 0.1.1 拼包和换版（B252）

依据 [ADR 0322](../adr/0322-publish-the-base-runtime.md)、[版权边界](../LEGAL.md)、[首次登记](firstopen.md)和 [ADR 0357](../adr/0357-prepared-seed.md)。2026-12-28 在 b2b93c2cf 上准备。未发布、未打标签。**还缺同一提交整编的归档、正式体积和摘要**。管理器的下载表仍指向已发布的 0.1.0。

## 包里有什么

[逐项清单](../../base/package-files.txt)列出 1,738 个文件。与本地 Wine 构建生成的 Makefile 安装表对过名字。两套 Windows 目录的 1,571 个 Wine 文件去掉 64 个，另加 19 个新路径，合计 1,526 个。覆盖同名文件不增加个数。是否带齐同一版的实现，还得靠从源码整编和启动验收。不要把夜间换过库的 rt 直接拿去发。

| 位置 | 个数 | 来历和用途 |
|---|---:|---|
| 根目录 | 1 | 管理器读版本和入口，安装时另写核对过的下载信息 |
| bin | 6 | 底座入口、宿主库、三个替身和接系统 WebKit 的 webview.so。Cargo 报告本次编译输出目录。旧脚本在本机把路径读成了 `/ntdll.so/Users/…/out` |
| lib | 6 | TLS、字体、手柄。核过 rt 里的六个库都是两级名字空间，除系统库外只找旁边的库。GnuTLS 找 Hogweed、Nettle、GMP，Hogweed 找 Nettle、GMP |
| lib/wine/x86_64-unix | 29 | Wine 的 Mac 接口、DXMT 和系统媒体解码接口。保留原 ntdll.so 供 wine.rs 认版本。win32u、winemac 用 bin 下的替身 |
| 两套 Windows 目录 | 768 + 758 | 系统库、工具、DXMT、ICU 和自建 DLL。控制台窗口两边共用一份 64 位程序。PowerShell 转交器每种位数的两个入口逐字比较。H.264 只覆盖 64 位，AAC 覆盖两种位数 |
| share/wine | 143 | wine.inf、76 份语言和排序数据、56 个 Wine 字体、10 份 WinRT 元数据 |
| share/icu、share/keainie | 2 | ICU 数据共用一份。登记顺序是先 32 后 64 位，随包只有 firstopen.bin，机器信息、registry.seed 和用户数据留在本地 |
| share/doc/keainie-base | 25 | 来源、[鸣谢](../../base/NOTICE)、作者和许可原文。逐字相同才共用一份，包括三份 COPYING.LIB 和 GnuTLS、libtasn1 两份 LGPL 正文 |

去掉 Unix 的 wine 启动器、16 位和 VxD 文件、winevdm、Wine 的示例游戏及补丁 0018 后不用的 winemenubuilder。保留能被其他软件按名字调用的系统工具。Mono、Gecko 继续用 wine-addons-1，PowerShell 引擎不在包里。按 [ADR 0329](../adr/0329-mesa-gl.md) 保留手工试验 Mesa 的入口，0.1.1 正式清单没有 Mesa 和 KosmicKrisp。

[拼包](../../base/pack.sh)先在同盘临时目录工作，缺文件、空文件、链接、多出的测试库或本机种子都过不了清单，验完才改名。登记指纹计入两种位数的文件和 wine.inf 的纳秒修改时间。此前 Mac 的 tar 已实测保留纳秒。这里先对齐到整秒以兼容只保留整秒的归档工具，解压后仍要看到「用拼包时登记的种子」。

## 体积账

[下载表](../../crates/keainie-wine/src/pins.rs)钉的 **正式 0.1.0 是 73,465,004 字节**。手头没有原归档。下表是控制变量的本地样本，不能用 83,273,656 减正式旧包大小来推算增长。两份都用发布设置的 macOS tar、xz 9 级。解压按文件长度相加，压缩字典跨文件共用，单项只列解压差。

| 本地样本 | 文件数 | 解压字节 | 下载字节 |
|---|---:|---:|---:|
| 旧标签 ca557616b 的 release 宿主 | 1,783 | 541,582,375 | 84,183,948 |
| 本轮 0.1.1 release 宿主，许可合并前 | 1,737 | 535,599,303 | 83,273,656 |
| 差 | −46 | −5,983,072 | −910,292 |

| 两个样本的变化 | 解压字节 | 原因 |
|---|---:|---|
| keainie-base、libbase_host.dylib、ntdll.so | +346,376、+3,147,816、+520 | 入口、宿主和系统调用转接的两次实际编译结果 |
| firstopen.bin | +2,776,788 | 随包带首次登记结果 |
| webview.so、两份 webview2loader.dll | +175,288、+185,069、+194,118 | WebKit 和 32、64 位程序两端 |
| 两份 conpty.dll | +29,177、+33,578 | 32、64 位伪控制台 |
| keainie-console.exe | +172,448 | 双击时的控制台窗口 |
| 两个 WindowsPowerShell/v1.0 入口 | +18,432、+20,992 | 按绝对路径转交命令 |
| 文档、许可和作者 | +105,666 | 样本阶段新增的十个文件 |
| 上述移除的 65 项 | −13,189,340 | 64 个 Windows 文件和一个 Unix 启动器 |

两边共用 rt 的 Wine、DXMT、ICU 等文件和顶层 powershell.exe，没量到 Wine 补丁、DXMT 新旧构建和原转交空壳的差值。样本没有 winecoreaudio.so、dxmt-LICENSE.OLD、rust.txt、wine-SOURCE.txt，沿用旧 SOURCE.txt。此后合并了重复许可，更新了鸣谢。正式工作流会重新生成每条路径的旧值、新值、差值和用途（sizes.tsv），多项、少项都拒收。

## 换版和中断

[安装测试](../../crates/keainie-wine/src/install/release.rs)用本地 tar.xz 和下载回调，经过真正的校验、续传、解包、换名、清缓存和环境配置读写。半截下载、staging 残片和配置临时文件都放在独立的测试家。旧版仍可选，新版续装后不自动换环境，再选新、旧、新三次，核对入口和存档。这里不执行样包程序。

[换版题](../../base/test-switch.sh)则直接启动两个宿主，在一个新 C 盘里让两种位数交替写文件和 HKCU，每回读回上一回写的值。第四次之前截断环境的登记缓存。首次拼完、新版压缩再解开后各跑一遍，输出相同。

~~~text
keainie-base-0.1.0 64 位：存档和登记项 0 → 1
keainie-base-0.1.1 32 位：存档和登记项 1 → 2
keainie-base-0.1.0 64 位：存档和登记项 2 → 3
keainie-base-0.1.1 64 位：存档和登记项 3 → 4
keainie-base-0.1.0 32 位：存档和登记项 4 → 5
~~~

只模拟中断留下的文件，未断电，未验同时运行的两个进程、真实 App 切换、窗口、声音或游戏。既有下载题在 download.rs:731 绑定回环地址被沙盒拒绝。独立的离线题不需要监听。

## 合树后验收

1. 在同一个 main 提交手动跑 dxmt.yml（features 留空）和 kosmickrisp.yml。再跑 wine.yml，勾 base，wine_run 留空，dxmt_run、mesa_run 填上一步两个运行号。整编依赖，勿用别的提交的 Wine。核对日志和下载的压缩包 SHA-256。
2. 打开 [底座发布草稿](../../.github/workflows/base-release.yml)，填三次运行号和已验收的摘要。默认只读验收。它会对照提交、DXMT 九个二进制和来源、Mesa 三个库、CrossOver、七个依赖和 ICU 的摘要，另核同次 DXMT 的打补丁源码包。原来漏传的 ICU .tgz 已加进 wine.yml。只收十份对应源码、底座包及校验单、sizes.tsv、SHA256SUMS。查看 verified-base 产物与作业摘要。
3. 本机复测用同一目录下两个原名归档和已核过的新版 .sha256。Apple 芯片 Mac、Rosetta 2、两套 MinGW、Python 3.9 起。另备约 1.2 GB 临时空间。在仓库根目录运行，回环题需在沙盒外。

~~~sh
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
export TMPDIR="$CARGO_TARGET_DIR"
python3 -B base/test-release.py -v
cargo test -j 3 --locked -p keainie-wine --lib install::release::
cargo test -j 3 --locked -p keainie-wine --lib halves_are_continued_and_bad_ones_are_thrown_away
base/test-package.sh keainie-base-0.1.0.tar.xz keainie-base-0.1.1.tar.xz "$(cut -d' ' -f1 keainie-base-0.1.1.tar.xz.sha256)" > sizes.tsv
~~~

4. 维护者确认要建草稿时，仍用同一提交和同一摘要，勾 draft 再跑。只有 main 的写作业可以建底座草稿，沿用已有附件页。[中英说明](../../base/release-0.1.1.md)随草稿带入。正式公开由维护者决定。公开以后才把作业摘要里的 Pin 加到 PINS 末尾，保留 0.1.0，复测 App 安装和切换。不要在现在填样包的摘要。

## 头一份候选：不能发（2026-12-30）

31e878373 上整编（dxmt.yml 52732200714、wine.yml 52732220922），73,757,680 字节，0.1.0 是 73,465,004。1748 个文件和清单相符，
0.1.0 和它来回换五次，存档和登记项都接得上。拿它从头跑小题整卷 791 行，补上附件页的 Mono 和 Gecko 以后只剩两样低：

- **childview.c 两种位数 0 / 208，真毛病**。底座照 winemetal.so 的 LC_UUID 认 DXMT，GitHub 编的那份不在名单里，不给窗口表，
  Metal 视图建不出来，D3D11 的窗口全画不出来。本机一直用登记过的那份，所以天天跑都看不见。改成认布局记号
  （DXMT 补丁 0018、`macdrv.rs` 的 `fits`），重编不用再登记。
- procways.c 5584 / 5593，不是毛病：程序拿错版本的过程取字，没有结尾，后面跟的是内存里的残值。同一份源码编成调试版是 5593，
  编成发布版就是 5584，库换谁的都一样。

下一份候选要在带 0018 的提交上重编 DXMT 和底座，两样都要。

## 第二份候选：没编出来（2026-12-30）

687be1e97 上 DXMT 编过（dxmt.yml 52775524343）；整编（wine.yml 52776869308）先是四回没分到机器，第五回编了三十五分钟，
Wine 全编过、装过，停在抄 `winevulkan.json` 那一行：源码在 `$src/wine/` 下面，写成了 `$src/`。那一行是补丁 0812 一起加的，
只有整编才走到。改对，并挪到编以前先查。拼包那一段在本机用现成的件走过一遍再推。

## 第三份候选：从头验完了（2026-12-31）

v5-116 那笔（c6d773fa5）整编的包，自编 DXMT 是同一笔的。只读发布验收过；.NET 32 项、安装包 92 项全过；换版来回，存档都在。

- **从 App 里走一遍**（`tools/milestones/M11-app.sh`，真窗口）五十项全过：装、点图标开、压缩再解开、卸载、坏安装包说人话、没存的先问。
  双击安装包到出窗口，头一回连建环境 1.4 秒，以后 0.7 秒；点图标到出窗口 0.46～0.59 秒。
- **二十五款常见软件**过二十二款。没过的三款停在登录页、许可页，要用户本人点。
- **Muck 主菜单** 144 帧（两轮），最长一帧 12.0、9.3 毫秒，占 0.88、0.89 个核；默认运行时 k8 是 137.6、138.9 帧，占 1.11 个核。

知道的毛病：程序放掉 Direct3D 11 设备时偶尔叫不醒编着色器的线程，程序退不掉。处理器全占满时约一千回一回，0.1.0 也有。
v5-118 修好（DXMT 补丁 0023），这份包里没有，写进了发布说明。
