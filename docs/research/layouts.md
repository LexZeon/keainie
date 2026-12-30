# 底座跟着 Mac 的键盘布局打字

2026-12-27，试做。[ADR 0338](../adr/0338-mac-keyboard-layouts.md) 记接口和取舍。微软《Keyboard Input Overview》分开扫描码、虚拟键和字符。苹果 UCKeyTranslate 还给出按下一个键要用的状态。先分别量这几件事，再看从按键到窗口的整条路。

## 只读地问 Mac

[对照程序](../../base/crates/host/examples/layouts.rs) 在主线程用 TISCreateInputSourceList 取数据，连没有启用的布局也列。它直接问底座建好的表，没开窗口、没切输入源、没改系统设置。以下从仓库根目录运行，复跑时换一个新的空目录给 KEAINIE_HOME。

```sh
export KEAINIE_BASE_HEADLESS=1 KEAINIE_HOME="$PWD/target-cx/layouts-home"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=4 CARGO_NET_OFFLINE=true
cd base
nice cargo run -j 4 -p base-host --example layouts > ../target-cx/layouts-final.tsv
wc -lc ../target-cx/layouts-final.tsv
```

实际输出节选。A、Z 后面是扫描码，1 后面是没按 Shift 时的字符，都是十六进制。

```text
nice: setpriority: Operation not permitted
2026-12-27 12:51:02.906 layouts[97706:124275991] Connection Invalid error for service com.apple.hiservices-xpcservice.
2026-12-27 12:51:02.906 layouts[97706:124275983] Error received in message reply handler: Connection invalid
00000409 com.apple.keylayout.US A=1e 1=31 Z=2c
00000407 com.apple.keylayout.German A=1e 1=31 Z=15
0000040c com.apple.keylayout.French A=10 1=26 Z=11
0000040a com.apple.keylayout.Spanish-ISO A=1e 1=31 Z=2c
00000419 com.apple.keylayout.Russian A=1e 1=31 Z=2c
00000411 无
   16901 3927801 ../target-cx/layouts-final.tsv
```

沙盒没有让 nice 改优先级，nice 仍然执行了后面的命令。上面的系统服务连接失败，枚举本身返回五张可读的表，程序退出码为 0。没提权，没另找办法连服务。日本这一项没有匹配到可读的布局，不能从这里断定机器上没有日语输入法。

按布局分，美、德、法、西、俄分别有 1793、5121、4353、5121、513 行。每张表先问 1 行布局、256 行键、256 行反查，其余问死键。下面从 key 行取无修饰、Shift、Ctrl+Alt、大写锁加 Shift 四列。冒号前面是返回值，后面是 UTF-16。

```text
00000409/key/41 1:0061 1:0041 1:00e5 1:0041
00000407/key/45 1:0065 1:0045 1:20ac 1:0045
0000040c/key/31 1:0026 1:0031 1:f8ff 1:0031
0000040a/key/c0 1:00f1 1:00d1 -1:007e 1:00d1
00000419/key/41 1:0444 1:0424 1:0192 1:0424
```

法语这一排要按 Shift 才出数字。德语右 Option 加 E 出欧元，西语这颗键出 ñ，俄语 VK_A 出 ф。Mac 的 Option 层有私用区字符，照样保留。

死键之后先带 `ToUnicodeEx` 的第 2 位预览，再真的按下同一键。逐列比较预览和实按，结果是 `preview 229376 different 0`。这只检查底座有没有把状态提前用掉。以下只抄第二键没加修饰的那一列。

```text
00000409/dead/45.6/45 1:00e9/1:00e9
00000409/dead/45.6/58 2:00b40078/2:00b40078
00000407/dead/dd.0/45 1:00e9/1:00e9
```

走过的弯路有两处。

- 法语把减号挪走了，旧表还留了一个减号。人造布局的 `french_position_does_not_leave_a_phantom_minus` 最先报 `left: 45`、`right: 0`。现在移走的虚拟键不再补美式字符。
- 美式右 Option 加 E 再按 E，第一版报 `-1:00e9/-1:00e9`。核对了 UniCharCount 的宽度，改用平台字长。又把苹果返回的状态和出字数一起印出来，才看到已合成 é 时状态还不为零。现在只在没出字却有后续状态时，才取它接空格的占位形式、报死键。下面是当时的输出，诊断打印已撤掉。

```text
实测 code=14 m=4 state=0->1 n=0 0 0
实测 code=14 m=0 state=1->65536 n=1 e9 0
```

## 哪些和真 Windows 已经不同

从仓库根目录拿 [2022](../../tools/nt-answers/window/windows-2022.tsv) 和 [2025](../../tools/nt-answers/window/windows-2025.tsv) 的美式答案分别比。旧题只覆盖下面这些映射格，不能当成六种布局的整卷。

```sh
python3 tools/nt-answers/layout_diff.py --old-us tools/nt-answers/window/windows-2025.tsv target-cx/layouts-final.tsv
```

两份结果相同，差异行从左往右是题名、Windows、Mac。

```text
美式 MapVirtualKeyEx 共 1536 格
差异 1 处 {'map2': 1}
map2/e2	5c	a7
```

| 美式题 | 真 Windows | 这台 Mac 的表 | 保留的理由 |
|---|---|---|---|
| VK_OEM_102 的 MAPVK_VK_TO_CHAR | U+005C | U+00A7 § | 直接读到的额外键键面 |
| 大写锁加 Shift 加 A | `1 0061 0000` | `1:0041` | Mac 这档仍给大写 |
| Ctrl+Alt 加 A | `0 0000` | `1:00e5` | 右 Option 用 Ctrl+Alt 表示，出 å |

右 Option 加 E 在 Mac 表上报 `-1:00b4`。旧卷里没找到这一组合的单独答案，等新卷核对。

微软《MapVirtualKeyExW》列出 0 至 4。第六种也问，类型 5 目前按旧题 `Window/kb_map_bad_type	0 0` 答 0。非美式的 OEM 编号、键名、控制字符要逐格核对，不能提前归到两种键盘本来就不同的名单里。

## 问真 Windows 的题

[layouts.c](../../tools/nt-answers/layouts.c) 只用公开接口，不建窗口。这里用 MinGW 交叉编译过，没有运行。GetKeyNameTextW 没有 HKL 参数，必须真的激活被问的布局。**只在可丢弃的 Windows 测试会话里跑**，不要在日常输入会话里跑。程序最后尝试恢复原 HKL，装过的布局可能还留在会话里。用 cmd.exe 收标准输出，留意退出码和 `/error` 行。

```bat
layouts.exe --isolated > layouts-windows.tsv
```

- `load` 问六个标准号能否装入、实际 HKL 和 KLID 是什么，尤其日语。若实际 KLID 不符就跳过，避免把别的布局记在这个号下。
- `key/kk` 逐键问 MapVirtualKeyExW 0～5、E0 和 E1 各问 1、3，GetKeyNameTextW 的第 24、25 位四种组合，再问 ToUnicodeEx 的 16 档。修饰位从低到高是 Shift、Ctrl、Alt、大写锁。核实 AZERTY、QWERTZ、俄文、OEM_1～8、102、JIS 和功能键的本地名字。
- `scan/hh` 一行列 U+hh00 到 U+hhFF 的 VkKeyScanExW，按低字节顺序每格四位。看同一个字符有几种打法时优先给哪一个。
- `dead/首键.修饰/次键` 逐档问同一死键按两下、接空格、能合成和不能合成时，返回几格、写什么、预览是否保留状态。特别看有没有 -2 和超过两格的答案。内置表如果没有这样的键，仍缺真机依据。小缓冲区截断、Alt 加小键盘、窗口拒绝和跨线程通知次序还要另问。

回到仓库根目录，用 [layout_diff.py](../../tools/nt-answers/layout_diff.py) 按列展开。缺整行单列有无，日语缺表也会列出。请保留原始的 Windows TSV，不能只留差异。

```sh
python3 tools/nt-answers/layout_diff.py layouts-windows.tsv target-cx/layouts-final.tsv > target-cx/layouts-diff.tsv
```

## 美式打一个 A 花多久

[量法](../../base/crates/nt/examples/layout_cost.rs) 固定一条 WM_KEYDOWN，扫描码 1E。每轮二百万次，九轮，取中位。每次让队列跟上按键状态、翻字符、投递、取出字符，输入和结果都过 black_box。改前用同一个循环，队列没有 layout 字段，调用 `keyboard::translate` 后把返回的消息交给 `q.post`。改后用预先建好的 `Table::us()` 和 `q.translate`。在 base 目录运行，沿用前面的环境变量。

```sh
nice cargo run -j 4 --release -p base-nt --example layout_cost
```

原生 release，每次纳秒，按轮次抄录。第二行是中途的数，最后一行已把“等下一个键”和“这格报死键”分开。

```text
改前  14.224 14.322 14.628 14.293 14.273 14.307 14.059 14.334 14.342
中间  11.273 11.205 11.287 11.216 11.036 11.300 11.284 11.114 11.302
改后  11.451 11.558 11.595 11.598 11.871 11.311 11.900 11.760 11.811
```

中位从 14.307 降到 11.598 纳秒，少约 18.9%。只说明队列翻译这段。没量系统事件、锁、焦点、热键、切换时建表、经 Rosetta 的程序和整次实按。后来改的消息过滤在取内部事件时用，这个循环不经过它。美式键位没变时跳过重排，发生过切换后仍要查焦点，整条路有没有变慢还不能下结论。

最早只量过旧 `keyboard::translate`，一千万次一轮，没有投递取出，不能跟上表相减。第一版带队列的试跑首轮也较慢，保留数字供复查。

```text
只翻字  5.378 5.362 5.461 5.391 5.340 5.376 5.265 5.162 5.140
初版   15.130 12.714 11.491 11.057 11.145 11.093 11.136 11.105 11.069
```

## 做到哪一步

- 布局数据按 Shift、大写锁、Option 三位建表。右 Option 默认借左 Ctrl 加右 Alt，因为微软《VkKeyScanExW》把 AltGr 表为 6。左 Option 留给菜单。环境内 `HKCU\Software\Wine\Mac Driver` 的字符串 `RightOptionIsAltGr` 设为 `n` 再开程序，两边都当 Alt。这里没有改用户的注册表。
- GetKeyboardLayout、名称和清单、装入和激活、查键、TranslateMessage、ToUnicodeEx、控制台、热键和 SendInput 已接上。keybd_event 仍走已有的 NtUserSendInput。KEYEVENTF_SCANCODE 换虚拟键，KEYEVENTF_UNICODE 走 VK_PACKET。按下和松开跨一次切换时要松原来的键。WM_INPUTLANGCHANGEREQUEST 由窗口选择是否交给默认过程，接受才换表并发 WM_INPUTLANGCHANGE。没前台窗口时直接更新本进程的表。
- 标准 KLID 只收 [mac_layout.rs](../../base/crates/host/src/mac_layout.rs) 列的几种。没认出名字借用 00000409，仍按实际数据翻字。同一个号的不同来源没法同时选。清单在进程内缓存，没做跨进程同步。注册表给 Layout Text 和 Preload，没造其他国家的布局 DLL。LoadKeyboardLayout 只认这批标准八位号，没做替代布局、输入法别名和全部 KLF 标志。
- 死键状态上限 128，单次最多 255 个 UTF-16 单元。-2、代理对、三格输出用人造数据测过。非美式功能键名仍沿用英语。德、法、西、日的 OEM 表还要核，北欧只做了标准号和实际字符，专有 OEM 和 JIS 额外键没补齐。没实测日语、北欧和中文输入法下的拉丁键盘。
- 等布局请求期间暂存至多 1024 个 Mac 按键事件。快速连续切换、焦点中途转移、只取键盘消息而始终不派发请求、跨进程窗口，都缺整条路的测试。
- 给输入法那条线：请只在输入法实际接手组字或提交时吃掉相应的按下和松开。普通键、右 Option 和布局死键继续交给键盘路径。提交的 Unicode 不要再让同一次按键出第二份 WM_CHAR。没改 cocoa/edit、calls/imc、IMM 或 TSF。

## 真机上请按这几下

等用补丁 0350 重建底座后，在隔离测试机已有的布局里试。这里只列按法，没有替用户切换输入源。

1. 普通 Unicode 编辑框和控制台各试一遍。美式按右 Option 加 E，全部松开，按 E，应出 é。再来一次，末键换成 X，应出 ´x。看消息是先 WM_DEADCHAR，再一条或两条 WM_CHAR。左 Option 仍应能走菜单。
2. 在可切布局的测试机上由本人切到德语。记下焦点窗口收到请求、顶层收到变化、子窗口收到变化的次序。按 Z、Y，虚拟键应为 Z、Y，扫描码应为 15、2C。再让窗口拒绝一次，确认后续键还按旧表翻。按住一个字母跨切换后松开，确认没有卡键。
3. 法语按 A、数字排的 1、Shift 加 1，应见扫描码 10、字符 & 和 1。登记字母热键再切换，检查热键跟字母，原始输入里的 WASD 四个位置不动。西语按 ñ，俄语按美式 A 的位置，看 ñ、ф 是否各出一次。
4. 开着中文输入法时，先看布局号和下层拉丁布局是否相符，再试一次组字提交。用 SendInput 送扫描码 15 和一对 UTF-16 代理单元，另试 keybd_event。记录编辑框、控制台的输出和实际消息，尤其检查有无重复字符。

## 检查记录

在 base 目录沿用前面的环境，跑了以下几组。layout 和 queue 过滤出的测试有重叠，不能把通过数加起来。另跑过 base-nt 的 keyboard 过滤和 base-host 的 mac_input 过滤，分别过 7 和 15 项。

```sh
nice cargo fmt --all --check
nice cargo clippy -j 4 -p base-host -p base-nt --all-targets -- -D warnings
nice cargo clippy -j 4 -p base-host --target x86_64-apple-darwin --lib -- -D warnings
nice cargo test -j 4 -p base-nt -p base-host --lib layout
nice cargo test -j 4 -p base-nt --lib queue::tests
nice cargo test -j 4 -p base-host --test keyboard_layouts --test main_thread
```

补测时只查按键，布局请求还没取走就放行了后面的键。第一次失败和改后输出如下。现在队列会先确认同一个 HKL 的请求已被取走。主线程测试检查启动时的加载情况，另用 otool 查了对照程序的直接依赖。

```text
test queue::tests::layout_waits_until_the_request_is_taken ... FAILED
  left: Some(LayoutReady(25))
 right: None

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 600 filtered out; finished in 0.01s
test queue::tests::layout_waits_until_the_request_is_taken ... ok
test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 968 filtered out; finished in 0.01s
test result: ok. 37 passed; 0 failed; 0 ignored; 0 measured; 950 filtered out; finished in 0.00s
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
交给主线程来回一次：中位 8.5µs，p99 13.125µs
main_thread：全过
$ otool -L target-cx/debug/examples/layouts
target-cx/debug/examples/layouts:
	/usr/lib/libobjc.A.dylib (compatibility version 1.0.0, current version 228.0.0)
	/usr/lib/libiconv.2.dylib (compatibility version 7.0.0, current version 7.0.0)
	/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1359.40.3)
```

C 题和控制台用 nice make -j 4 调 x86_64-w64-mingw32-gcc。题用 `-std=c11 -Wall -Wextra -Werror`，链 user32。控制台第一次没给项目的 `-municode`，报 `error: passing argument 2 of 'LoadCursorW' from incompatible pointer type`，补上项目的 Unicode 入口、窗口和链接选项后两份都编过了。没启动这两个 exe。

```text
$ git apply --check --directory=cx-things/wine base/wine-patches/0350-user32-load-layout.patch && echo '0350 预检通过'
[attr]generated gitlab-generated linguist-generated=true not allowed: cx-things/wine/.gitattributes:1
[attr]generated gitlab-generated linguist-generated=true not allowed: cx-things/wine/.gitattributes:1
0350 预检通过
```

这只查补丁能否套用。没重编 Wine 和整套底座，没跑完整的 scripts/check.sh，没测真实 GUI、系统布局通知和跨进程热键。工作目录内的 target-cx 连原有文件共 495M。
