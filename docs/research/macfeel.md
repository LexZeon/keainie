# 在 Mac 上用 Windows 程序，2026-12-27

第一批的命名板已由维护者在沙盒外[补跑通过](#沙盒外补跑2026-12-27)。第二批的[拖入、拖出和手测程序](drop.md)、
捏合、应用外观、网页交接都已写入源码。本轮只做无窗口检查，没有用通用剪贴板、打开网址或运行用户的软件。
第三批的七项进度和手测办法见[第三批](#第三批-b162)。普查表记现在的状态，前两批实录保留当时的结果。

## Mac 操作普查

依据是这次克隆的源码。行号相对 `base/crates/host/src/`，`N/` 指 `base/crates/nt/src/`，补丁在 `base/wine-patches/`。
覆盖面按会用到的程序种类估计，没有用户统计。工作量指补足右边所列缺口的粗估，含写题与实机核对，小约 1–2 人日，中约 3–7 人日，大为一周以上。

| 操作 | 现在到哪一步、依据 | 还差什么 | 多少程序会碰到 | 补齐 |
|---|---|---|---|---|
| 双指捏合缩放 | 本轮接入。`cocoa/macfeel.rs:14–43` 累积手势，`mac_input/command.rs:111` 配对 Ctrl。离线测过 | 实机看方向、焦点、嵌套视图、与真 Ctrl 同按 | 多，浏览、文档、画图 | 小 |
| 惯性和平滑滚动 | 第三批。`calls/trackpad.rs` 按设备、手势阶段和惯性分开算。整格、细分、短拨累计已测 | 触控板实滚、收细分但没声明的程序 | 很多，所有长页面 | 中 |
| 横滚 | 第三批。`cocoa.rs` 取系统调过方向的两轴，余量分开，双轴单测过 | 真机切自然滚动、惯性跨窗 | 多，表格、时间轴、画布 | 小 |
| 左右滑翻页 | 第三批部分接入。`calls/trackpad.rs` 查本控件和上层横滚条，边缘单向滑才翻页 | 自绘控件查不到边界时只横滚。实测阈值和方向 | 中，浏览器、阅览器 | 中 |
| 绿按钮全屏 | 部分。`cocoa.rs:318–339,1622` 有原生可变大小窗口和 toggleFullScreen: | 真点绿钮、进出独立空间、恢复窗口及程序自绘边框待验 | 多，普通有标题栏窗口 | 中 |
| 分屏、平铺 | 未证实。`cocoa.rs:323–339` 把 WS_THICKFRAME 映射为 Resizable | 悬停绿钮能否选分屏、最小尺寸限制和退出恢复 | 多，可调大小的窗口 | 中 |
| 跟随深浅色 | 第三批。`cocoa/macfeel.rs` 更新偏好，窗口广播已联测。0322 接 UISettings 三个入口 | 完整 Wine、真实颜色回调和原生标题栏待验。未做系统控件换肤 | 多，主动读取偏好的程序先受益 | 大 |
| 点网址 | 本轮 `0079-shell32-web.patch:11`、`cocoa/macfeel.rs:100`。普通 HTTP(S) 打开交给 NSWorkspace，离线仅验筛选 | 换新 shell32，实点一次，检查失败时的回退。程序自带网页控件不经此处 | 很多，帮助、链接、登录入口 | 小 |
| 用 Mac 的程序打开文件 | 没有通用转交。`N/file_types.rs:105` 走 Windows 关联，`cocoa/macfeel.rs:100` 不收 file URL | 需要明确的“用 Mac 打开”、已授权盘符还原、选应用与错误反馈 | 多，附件、导出、预览 | 中 |
| 打印到 Mac 打印机 | 不通。`calls/find.rs:266–279` 的 NtGdiOpenDCW 遇打印机返回 0 | 从枚举、页面设置、打印 DC 到打印作业和取消都要接 | 中，办公、票据、制图 | 大 |
| 听写 | 第三批。`cocoa/edit.m` 和 `calls/edit.rs` 接普通 Unicode EDIT，按 UTF-16 替换 | 听写改词、输入法候选框和切焦点实测 | 中，编辑与聊天 | 大 |
| 表情面板 | 第三批。Ctrl-Cmd-空格留给系统，普通 EDIT 接提交。组合表情、代理对和删除已单测 | 面板实选，连选及撤销 | 多，文字输入 | 中 |
| Cmd-重音键（`⌘` 加反引号）换窗口 | 第三批。`cocoa/dock.rs` 同进程窗口正反向循环已单测 | 真机验模态、不同空间和多个进程 | 多，多文档和工具窗 | 小 |
| 程序坞图标 | 有。`shells.rs:245,365,445` 建带图标的壳，首次从命令行开的下次才用上 | 查首次启动、升级和多实例是否重复图标 | 很多，带窗口的程序 | 小 |
| 程序坞右键菜单 | 第三批。`applicationDockMenu:` 列自己可激活的顶层窗口，点选交窗口线程还原和激活 | 程序坞实点、最小化和重名窗口 | 中，多窗口程序 | 中 |
| 最小化动画 | `cocoa.rs:984–997` 有标题栏的用 miniaturize:，无边框的 orderOut: | 实看系统动画、还原焦点。无边框窗口没有同样的动画 | 多，普通窗口 | 小至中 |
| 文件对话框里认出共享的 Mac 文件夹 | 第三批。[ADR 0332](../adr/0332-mac-places.md)：`env share` 共享过的文件夹，「此电脑」里盘名就是它的名字 |
| 截图 | `mac_input/command.rs:47–55` 放行 Cmd-Shift-3 到 6 和加 Ctrl 的组合。`calls/odds.rs:149` 有捕获限制 | 实机查窗口、透明边、受限窗口和截图粘贴。没有实截 | 很多，窗口程序 | 小至中 |
| 暂停、播放键 | 第三批。`cocoa/media.m` 接系统媒体命令，后台静音过滤和按键、应用命令已联测 | 系统是否把媒体命令给当前进程，后台播放、暂停后路由 | 中，音视频、游戏 | 中 |
| 休眠、合盖和唤醒 | 第三批。`cocoa/sleep.rs`、`N/timer.rs`、0321。通知顺序、两种时间、关句柄已测 | 实睡、屏幕和机器的电源断言、32 位实机验证 | 很多，长时间运行的程序 | 大 |
| 摄像头 | 未证实。`shells.rs:445–460` 的壳没有摄像头用途说明，没找到视频采集桥 | 权限提示、设备枚举、画面格式、热插拔和断开 | 较少，会议、直播 | 大 |
| 麦克风 | 未证实。`unix_libraries.rs:668` 测到音频库名，`runtime_registry.rs:1431` 测到枚举类，`shells.rs:445–460` 未列用途 | 需要授权、实际输入端点及录音、静音、切设备测试 | 中，语音、录音、联机 | 大 |

### 本轮接了哪三处

- Apple `NSResponder.magnifyWithEvent:`、`NSEvent.magnification` 和微软 `WM_MOUSEWHEEL`。只在 Windows 内容视图响应。
  每累计约 10% 送一格 120，这是本项目的手感选择。开始、取消和结束清余量。已发出的任一侧 Ctrl 仍由原来的手指松开。
- Apple `NSApplication.effectiveAppearance`、`NSAppearance.bestMatchFromAppearancesWithNames:` 和 KVO。第一次打开
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` 时才取，变化交给工作线程。
  参考微软 `UWPAppsUseLightTheme` 亮暗语义，把 `AppsUseLightTheme` 映射为 DWORD 1 或 0。用本进程的键值和原有通知机制，
  不给其他程序写永久设置。没有假定所有程序都读这把键。**待问真 Windows**：切换“默认应用模式”前后分别跑
  `reg query "HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize" /v AppsUseLightTheme`，
  核对类型、数值、首次未设置时是否缺省，以及顶层窗口实际收到的 WM_SETTINGCHANGE 参数和次序。暂未仿造这个广播。
- 微软 `ShellExecuteExW`、`SHELLEXECUTEINFOW` 和 Apple `NSWorkspace.openURL:`。默认操作或 open，只有 HTTP(S) 且有主机的网页才转交。
  不把链接拼成命令。不代开本地文件、带用户口令的网址、指定类、提权或其他协议。交不出去时继续原处理。
  从别处拖一个网址进来只给数据，不触发此操作。

### 第二批的剪贴板

Apple `NSPasteboardItemDataProvider` 的同步提供方法要在返回前交好数据。此前实板题用 libtest 线程直接问板，
`--test-threads=1` 仍然是后台线程。这次改为[独立入口](../../base/crates/host/tests/named_board.rs)，由 Mac 主线程接单。
`cocoa/pasteboard.rs:368–408` 在主线程持有 item、交数据和释放，工作线程请求 WM_RENDERFORMAT。
等待期间主线程继续处理窗口和重入请求，最长约 31 秒。`calls/clipboard.rs:796` 用原子状态合并重写请求，问程序、交给 AppKit 时不持剪贴板锁。
写好以后主线程只记 changeCount。图片透明度和颜色走[同一份转换](drop.md#图片和临时文件)。

本轮独立入口第一次访问命名板的实录如下。未重试，没有拿通用板替代。仍需在沙盒外看延迟兑现警告是否消失。

```text
板 org.keainie.macfeel-second.K9w4bY
Error: "命名板没有 changeCount"
error: test failed, to rerun pass `-p base-host --test named_board`
```

见[复测命令](#沙盒外复测)。真实窗口的捏合、外观、网页和双向拖放见[沙盒外手测](drop.md#沙盒外手测)。

## 第二批无窗口检查

仓库根目录、zsh。`nice` 每次都报告 `nice: setpriority: Operation not permitted`，没有提权，命令自身照常运行。
Clippy 一开始报 fetch_update 已弃用，try_update 又超过项目最低 Rust 1.91。换成 swap 和 compare_exchange 后两个架构都通过。
i686 探针最初的 SIZE_T 打印类型不匹配也已修好。没有跑会另设构建目录或要求窗口服务的整套脚本。
本轮结束时 `du -sm target-cx` 读到 674 MiB。这里列的是实际选测，另有[手测程序和拖放补丁的检查](drop.md#本轮实录)。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=4 MAKEFLAGS="-j 4"
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/second.XXXXXX")"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base" TMPDIR="$KEAINIE_HOME" KEAINIE_BASE_PASTEBOARD="macfeel-${KEAINIE_HOME##*/}"
(
set -e
cd base
nice cargo fmt --all --check
for arch in native x86_64-apple-darwin; do
    args=()
    if [ "$arch" != native ]; then args=(--target "$arch"); fi
    nice cargo clippy --offline --locked -j 4 -p base-host --lib --tests --features named-board "${args[@]}" -- -D warnings
    nice cargo test --offline --locked -j 4 -p base-host "${args[@]}" --lib -- cocoa::macfeel:: p3_and_alpha mac_input:: \
        file_drop:: calls::clipboard:: calls::stage:: calls::hook:: \
        cocoa::pasteboard::tests::our_tiff cocoa::pasteboard::tests::only_a_real --test-threads=1
done
nice cargo test --offline --locked -j 4 -p base-host --target x86_64-apple-darwin --test user_callbacks -- --test-threads=1
nice cargo test --offline --locked -j 4 -p base-host --target x86_64-apple-darwin --test windows stage_command -- --nocapture
nice cargo test --offline --locked -j 4 -p base-host --target x86_64-apple-darwin --test main_thread
nice cargo test --offline --locked -j 4 -p base-nt --lib -- clipboard:: registry::
nice cargo build --offline --locked -j 4 -p base-host --lib --bin keainie-base --target x86_64-apple-darwin
)
```

依次是原生、x86_64、用户回调、Command 台子、主线程、底座注册表和剪贴板，重复的单项名称只摘一次。

```text
test calls::file_drop::outgoing::tests::short_file_does_not_count_as_complete ... ok
test cocoa::macfeel::tests::appearance_is_an_application_preference ... ok
test cocoa::macfeel::tests::only_web_links_reach_the_workspace ... ok
test cocoa::macfeel::tests::zoom_is_paired_and_fractional ... ok
test cocoa::pasteboard::tests::p3_and_alpha_take_the_same_route ... ok
test result: ok. 49 passed; 0 failed; 0 ignored; 0 measured; 532 filtered out; finished in 0.24s
test result: ok. 49 passed; 0 failed; 0 ignored; 0 measured; 636 filtered out; finished in 0.35s
test image_larger_than_the_stack ... ok
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
test stage_command_reaches_hook_hotkey_state_and_raw_input ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 47 filtered out; finished in 0.11s
交给主线程来回一次：中位 8.833µs，p99 22.708µs
main_thread：全过
test result: ok. 60 passed; 0 failed; 0 ignored; 0 measured; 904 filtered out; finished in 1.05s
```

无窗口启动配对的主程序和动态库，按 scripts/check-base.sh 的方法不带参数运行。命令是
`nice "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base"`，退出 126，实录如下。

```text
nice: setpriority: Operation not permitted
没能运行：用法：keainie-base [--ntdll-start] <ntdll.dll> <程序.exe> [参数…]
```

## 第一批的 Command 到了哪里

[Apple《Mac 键盘快捷键》](https://support.apple.com/zh-cn/102650)列出系统组合和行首、文档首尾等操作。
按本次约定只保留下表的系统组合。原先 [take_event](../../base/crates/host/src/cocoa.rs#L1551)
把带 Command 的普通键也交回 AppKit，Windows 程序等不到 Ctrl-V。

| 操作 | 现在交给谁 | 验过什么 |
|---|---|---|
| 只按 Command 再松开 | 不发键。遇到普通键或点击才先送同侧 Ctrl | 单测和台子查按键状态，点击测到投递按钮之前的按键序列 |
| Cmd-Q、H、M，Ctrl-Cmd-F | 调 AppKit 的退出、隐藏、最小化、全屏动作 | 单测确认不借 Ctrl。窗口效果没试 |
| Cmd-Tab、Cmd-重音键及其反向切换，Cmd-空格、Ctrl-Cmd-空格，Cmd-Shift-3 到 6 及加 Ctrl 截图 | 留给 Mac。系统先截走的按键这里收不到 | 单测查分流，没有触发系统动作 |
| Cmd-左、右，Cmd-上、下 | Home、End，Ctrl-Home、Ctrl-End | 单测查按下、重复、先松哪一个、切走。真按的 Ctrl 保留 |
| 控制台 Cmd-C、Cmd-V | 直接发 WM_COPY、WM_PASTE。没有选区也不送 Ctrl-C | 单测查没有 C、V 键消息，控制台重新编过，没跑真窗口 |
| 左右 Command 各自改回 Windows 键 | 启动时读 HKCU 下的 `Software\Wine\Mac Driver`。LeftCommandIsCtrl、RightCommandIsCtrl 缺省开，字符串 n 或 N 对应同侧 Win | 测了空键、单侧 N、另一侧 n 和两边同时按 |

设置依据是 [add_modifier_keys](../../crates/keainie-wine/src/lib.rs#L159)。底座读自己所用的 HKCU，没有验证 App 写的值能否跨环境带过来。
[按键配对](../../base/crates/host/src/mac_input/command.rs#L168)在事件出队时处理 keyUp，不依赖窗口收到它。松 Command 归还借的键。
切走时把尚未松开的普通键也一并松开，晚来的 keyUp 不重发。按着 Command 点回窗口，激活通知保留这次点击借的 Ctrl。

微软 [LowLevelKeyboardProc](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc)
要求在安装线程、更新异步状态前问钩子。[KBDLLHOOKSTRUCT](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-kbdllhookstruct)
规定扩展键和松开标志。[这次实现](../../base/crates/host/src/calls/hook/keyboard.rs#L20)只接本进程从 Mac 输入通道收到的键。
取出钩子后放开锁再回调，跨线程等答复最多一秒。没有做跨进程的低级钩子、鼠标钩子或 SendInput 的低级钩子。
[ADR 0328](../adr/0328-resident.md) 的前台 Win 组合也改成按转换后的键判断，后台没有占用全 Mac 的 Command。

[台子联测](../../base/crates/host/tests/windows.rs#L3619)把脚本行交给[台子的按键解析](../../base/crates/host/src/calls/stage.rs#L72)，
另开线程送入底座。安装钩子的线程取消息，核对回调、GetAsyncKeyState、WM_HOTKEY 和 WM_INPUT。
先按右 Command 加 Tab，无按键。接着 V 触发登记的 Ctrl-V，热键吃掉按下，松开仍到原始输入。
钩子拦下 X，异步状态和原始输入都没有 X。最后按左 Command 加 A 再切走，A 和左 Ctrl 各松一次。
这里跑的是底座的 x86_64 测试窗口和回调，没有启动 Windows 的 exe，也没有测 Carbon 真登记。

台子和假键鼠脚本都认 `command left down`、`command right up` 这种写法。台子 key 用 Windows 虚拟键，假键鼠用 Mac 键码。
下面两段分别是台子和假键鼠的 Cmd-V。台子还认 `inactive`，可插在松 V 前试切走。

```text
command left down
key 56 down
key 56 up
command left up
```

```text
command left down
key 09 down
key 09 up
command left up
```

## 第一批剪贴板

[Apple 2025 年 4 月的 AppKit 更新](https://developer.apple.com/documentation/Updates/AppKit)说的是为即将到来的隐私提示做准备。
判断条件是用户在系统认作粘贴的界面上操作。不能据此说每台 15.4 的 Mac 都必定弹窗。
[NSPasteboard.AccessBehavior](https://developer.apple.com/documentation/appkit/nspasteboard/accessbehavior-swift.enum)
区分允许、拒绝、询问。命名板不能验证通用板的提示。

[NSMenu.performKeyEquivalent:](https://developer.apple.com/documentation/appkit/nsmenu/performkeyequivalent%28with%3A%29?language=objc)
能让对应菜单项执行动作。[这里](../../base/crates/host/src/cocoa/paste.rs#L8)把原来的 Cmd-V 键盘事件交给带标准
`paste:` 动作的菜单，在动作里[读这一次的公开格式](../../base/crates/host/src/calls/clipboard/paste.rs#L92)，然后才送 Windows 按键。
按 changeCount 核对，换板、自己发布或离开前台时丢弃。底座自身的延迟格式仍按需向主人要。
[平时轮询](../../base/crates/host/src/calls/clipboard.rs#L365)只看编号和类型。
[程序主动索取内容](../../base/crates/host/src/calls/clipboard.rs#L763)时没有同一回快照仍按原路读，可能触发提示。
公开文档没保证单独建的菜单在这种事件循环里会获准，也没承诺异步请求有多长的免提示时间。是否免提示要用真键再试。

[矩阵](../../base/crates/host/src/calls/clipboard/matrix.rs)分别测两个方向。离线用相同的格式选择和转换函数，实板用命名的 NSPasteboard。
Windows 往外只检查 Mac 的公开格式，避免读回自己留的 Windows 原样数据。

| 样本 | Mac 到 Windows，离线 | Windows 到 Mac，离线 | 命名板（第一批沙盒内） |
|---|---|---|---|
| 中文换行、表情、长文本 | UTF-16、CRLF、末尾零逐字节通过 | 恢复 UTF-8 和换行通过 | 第一项尚未写入 |
| 网页、RTF | HTML Format、Rich Text Format 通过 | 网页内容和 RTF 字节通过 | 未到 |
| PNG、TIFF、半透明绿和不透明红 | ImageIO 解码、PNG 原字节、DIBV5 透明度、DIB 白底通过 | PNG 原字节、DIBV5 转 TIFF 通过，普通 DIB 像素单测通过 | 未到 |
| 同时有 PNG 和 TIFF 的模拟截图 | 两种 DIB 和注册 PNG 格式通过 | 各格式分开测，未做真截图 | 未到 |
| 单文件、两文件、文件夹 | 已映射 W 盘，CF_HDROP 的文件名和次序通过 | 还原测试目录中的路径通过 | 未到 |

文件清单按[微软 DROPFILES](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/ns-shlobj_core-dropfiles)处理。
任一项无法表示就不交残缺的清单。没有因为读剪贴板而自动共享整个父目录。访达里尚未映射到环境的路径仍是缺口。

## 第一批输出

沙盒不准 nice 改优先级。每次都保留了 nice，它自己继续执行了命令。没有提权。下面依次是原生、x86_64 的宿主选测，base-nt 选测和 x86_64 台子联测的输出摘录。
两种架构都跑了 base-host 的 `--lib --tests` Clippy，开启 `-D warnings`。没有跑全仓库检查。

```text
nice: setpriority: Operation not permitted
test result: ok. 31 passed; 0 failed; 1 ignored; 0 measured; 532 filtered out; finished in 0.21s
test result: ok. 31 passed; 0 failed; 1 ignored; 0 measured; 636 filtered out; finished in 0.34s
test result: ok. 52 passed; 0 failed; 0 ignored; 0 measured; 912 filtered out; finished in 0.00s
test stage_command_reaches_hook_hotkey_state_and_raw_input ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 47 filtered out; finished in 0.10s
```

离线双向转换的输出摘录如下。

```text
test calls::clipboard::matrix::public_formats_both_ways ... public.utf8-plain-text 双向 13 字节
public.utf8-plain-text 双向 4 字节
public.utf8-plain-text 双向 1441792 字节
public.html 双向 17 字节
public.rtf 双向 17 字节
public.png 双向 72 字节
public.tiff 双向 206 字节
test calls::clipboard::matrix::file_lists_both_ways ... CF_HDROP 双向 ["一 1%.txt"]
CF_HDROP 双向 ["一 1%.txt", "二.txt"]
CF_HDROP 双向 ["目录"]
```

## 沙盒外复测

第一批忽略的实板测试单独跑过一次。第一次问命名板就拿不到编号，没有换通用板或重试。输出只说明这一回读不到，不能据此确定是哪一层拒绝。
后来加了对粘贴快照、发布后编号和整批清单的断言，实板部分仍待跑。

```text
running 2 tests
test calls::clipboard::matrix::named_board_both_ways ... 板 org.keainie.macfeel-cx-67500
Error: "命名板没有 changeCount"
FAILED
test calls::clipboard::matrix::pixels_survive_image_io_and_dib ... ok

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 559 filtered out; finished in 0.04s
```

第二批从仓库根目录开一段新终端会话。下面给这一次单独起名，只补跑命名板。测试本身遇到通用板会拒绝。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=4
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/macfeel.XXXXXX")"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base" TMPDIR="$KEAINIE_HOME"
export KEAINIE_BASE_PASTEBOARD="macfeel-${KEAINIE_HOME##*/}"
(cd base && nice cargo test --offline --locked -j 4 -p base-host --features named-board --test named_board)
```

用上面同一组环境变量重跑选测和控制台编译。

```bash
(cd base && nice cargo test --offline --locked -j 4 -p base-host --lib -- mac_input:: calls::clipboard:: calls::stage:: cocoa::hotkey:: calls::hook:: --nocapture --test-threads=1)
(cd base && nice cargo test --offline --locked -j 4 -p base-host --target x86_64-apple-darwin --test windows stage_command -- --nocapture)
(cd base && nice cargo test --offline --locked -j 4 -p base-nt --lib -- clipboard:: hook:: hotkey:: letter:: input::)
MAKEFLAGS="-j 4" nice base/shell/build-console.sh "$CARGO_TARGET_DIR/console"
```

控制台要和新编的 `keainie-console.exe` 配套，[启动处](../../base/crates/host/src/run.rs#L1023)从 ntdll 同目录找。上面的编译命令只在 target-cx 里出文件，不替换运行时。
实机另用隔离的测试账户和测试内容，手按 Cmd-V 看是否提示，比较切到窗口等几秒和真正粘贴的时机。
再试按住 Cmd 连贴、两种松键次序、切走回来直接打字、Cmd-点击多选、控制台有无选区按 Cmd-C。
用系统截图送一张带透明边缘的窗口图，核对颜色和边缘。假键鼠和命名板都不能代替这些检查。

## 第一批工作区检查

底座的 `cargo fmt --all --check`、`git diff --check` 和本页本地链接检查通过。构建和本轮临时文件合计 `468M`。
最后把本轮的临时目录收进 target-cx 后，同一条命令里 Git 查询临时目录有下面的警告，Git 仍输出了工作区状态。没有提权或另找目录重试。

```text
git: warning: confstr() failed with code 5: couldn't get path of DARWIN_USER_TEMP_DIR; using /tmp instead
```

## 沙盒外补跑（2026-12-27）

自己起名的板、两边真的 `NSPasteboard`：`named_board_both_ways` 过，0.71 秒。文字（中文、表情、很长的）、`public.html`、`public.rtf`、`public.png`、带透明度的 PNG 和 TIFF（格式 8、17）、
仿的系统截图、一个和两个文件、一个文件夹，两个方向都对。系统在后台线程上要求兑现时说了一句 `synchronous promise fulfillment requested from a background thread`，内容照样到，记一笔。
真手按 Cmd-V 会不会弹「允许粘贴」还没看。

## 第二批沙盒外补跑（2026-12-27）

`KEAINIE_BASE_PASTEBOARD=<自己起的名> cargo test -p base-host --features named-board --test named_board`：双向和延迟兑现全过，后台线程兑现那句警告没有了。
审的时候改了一处：图拖进老软件以后，程序拿到的是临时夹里的一份 `Image.png`，改完直接按「保存」就存回那里。原来程序一退整个夹子都删，改成交出去以前记下 inode、大小、时间，
只收没动过的，改过的和新添的留着（`what_the_program_saved_here_is_kept`）。真手拖进、拖出、捏合还没看。


## 第三批 B162

2026-12-27。先读 [LEGAL](../LEGAL.md)、[第二批](drop.md) 和 ADR 0040、0075、0157、0164、0174、0320、0327。
按七项顺序先做各自的无窗口检查，最后合起来测。没有接触个人文件夹、系统剪贴板、真实音频或用户的程序。
依据列的是公开接口名，沿用的真机题另标。沙盒里没有联网查新的文档。手感、入口开关、通知映射是本项目的取舍。

### 1　文件框和此电脑

微软 GetVolumeInformationW，Apple FileManager.displayName(atPath:)。用户用 `env share` 固定共享过的文件夹，盘的卷名就是它在访达里的名字，
「此电脑」和文件对话框照系统的规矩显示它（[ADR 0332](../adr/0332-mac-places.md)）。换挂、断开、目录换了人，都不给名字。
`files/places.rs` 核对当前共享，`calls.rs` 查盘根时给卷名。不枚举文稿、下载、桌面，不改已知文件夹、存档和权限。
头一版还在对话框左边另加一列，要用户再写一条记录才出现，审的时候去掉了：共享本身就是用户选过了。

### 2　滚动和翻页

Apple NSEvent 的 scrollingDeltaX/Y、hasPreciseScrollingDeltas、isDirectionInvertedFromDevice、phase、
momentumPhase、isSwipeTrackingFromScrollEventsEnabled。微软 WM_MOUSEWHEEL、WM_MOUSEHWHEEL、RAWMOUSE、
SCROLLINFO、SetPropW、WM_APPCOMMAND。`cocoa.rs` 将两轴一起传给 `calls/trackpad.rs`，系统已经按自然滚动设置换过方向，
只转 Windows 横轴正号。惯性沿用原目标。取消、换目标、换精度清余量，同一目标的短拨可累加。

- 48 个 AppKit 点折一格，传统轮按格。原始鼠标输入保留细分。普通消息缺省只发 ±120，每个方向分别累计，凑不足一格不发。
  Windows 公开接口没有给出通用的接收端精度声明。控件或上层窗口可用 `SetPropW(hwnd,L"Keainie.PreciseWheel",(HANDLE)1)` 选细分。
  不按程序名猜。只靠普通消息收细分而未声明的程序目前仍收整格。
- 系统允许翻页、没注册原始鼠标、能查到横滚条且该方向本层和上层都滚不动才考虑。纯横向松手满 72 点只给一次前进或后退，惯性不再翻。
  斜滚、回到可滚区、距离不足的交回滚轮。查不到的自绘页面保留横滚，可能不会翻页。

### 3　休眠、唤醒和别睡

Apple NSWorkspace.notificationCenter 的 willSleepNotification、didWakeNotification、screensDidWakeNotification，
微软 WM_POWERBROADCAST、PBT_APMSUSPEND、PBT_APMRESUMEAUTOMATIC、PBT_APMRESUMESUSPEND。
`cocoa/sleep.rs` 随首窗订阅。睡前排 4，唤醒排 18，屏幕醒来或首次按键、点击、滚动补一次 7。
只通知本进程当前桌面的顶层窗口。排队不阻塞系统休眠，不能保证每个窗口都在断电前处理完。

微软 WaitForSingleObject、WaitForMultipleObjects、SetWaitableTimer、FILETIME，Apple clock_gettime。
按 Windows 8 以后的语义，负数相对等待走 Mac 的运行时间，正数截止时刻按系统钟复查。
单等、多等、I/O 完成等待、延时和可等待计时器按此区分。周期错过多次只置位一次。
无窗口沿用已有的共享页时钟，系统钟和运行时间相差跳过一秒才叫醒等待者重查，短于阈值的跳变可能晚发现。
没有实睡校准，没加恢复设备、唤醒机器或定时器 APC。

微软 SetThreadExecutionState、PowerCreateRequest、PowerSetRequest、PowerClearRequest、POWER_REQUEST_TYPE、CloseHandle，
[feel.c](../../tools/nt-answers/feel.c) 的 [Windows 2025 答案](../../tools/nt-answers/feel/windows-2025.tsv)
里，空原因成功，版本 0、标志 1 成功，版本 1 或标志 0 报 87。题跳过了标志 2，不能据此推断详细原因。
显示、系统、离开、继续执行各能连要两次，撤两次成功。没要过、拿另一对象撤、第三次撤、类型 4、5、−1
都报 50。空句柄、事件和已关闭的句柄报 6。复制失败报 5，零等待回 4294967295。
线程临时要一次系统运行不覆盖常驻值，前后两次旧值都是 80000002。
已经过去一分钟或正到期的绝对定时器立即触发，第二次等，单次超时（102），周期 100 毫秒的成功（0）。
这道题没有真的让机器睡过去。

Apple IOPMAssertionCreateWithName、IOPMAssertionRelease、
IOPMAssertionDeclareUserActivity。0321 把三种请求操作交给底座，同进程每对象每类型计数，和各线程的请求合并，
放锁后才调宿主。屏幕和系统分开要，离开模式和继续执行都按保持系统运行处理。最后一个句柄关掉、线程退出会撤相应部分，
进程退出由系统回收。没有按音视频内容猜是否保亮。底座拒绝复制请求句柄。0321 已接 32 位转发，真实电源断言和实睡仍待验。

### 4　播放、上一首、下一首

Apple MPRemoteCommandCenter、MPRemoteCommand.addTarget(handler:) 和 Core Audio 的 AudioObjectGetPropertyData、
kAudioHardwarePropertyTranslatePIDToProcessObject、kAudioProcessPropertyIsRunningOutput。微软 Virtual-Key Codes、
MapVirtualKeyW、WM_KEYDOWN、WM_KEYUP、WM_APPCOMMAND。
[真 Windows](../../tools/nt-answers/feel/windows-2025.tsv) 的前台窗口有焦点子窗口。
先给子窗口应用命令，没接才传给顶层，来源仍是子窗口，设备和键状态都为 0。
随后子窗口才收到按下（100）和松开（101）。子窗口接下命令也仍有这两条键消息。
B3、B0、B1、B2 分别是命令 14、11、12、13。AD、AE、AF 三个音量键只有按下和松开。
下面是播放暂停没人接的一次。

```text
press b3 eat 0
  C command 14 device 0 keys 0 from-self
  T command 14 device 0 keys 0 from-other
  C key 100 vk b3 lp 01000001
  C key 101 vk b3 lp c1000001
```

`cocoa/media.m` 等普通窗口显示后再排安装，不开音频设备，查输出只问本进程已装入的 Core Audio。
前台给焦点窗口，后台有正在运行的输出才给自己的窗口，不抢前台。三个键是 B3、B1、B0。播放、暂停都合成播放暂停键。
取走按下时发送一次应用命令。系统挑哪个媒体会话、静音但输出流仍在运行的情况有待实测，没装全局键盘钩子。

### 5　表情、听写、候选字

Apple NSTextInputClient.insertText(_:replacementRange:)、selectedRange、markedRange、firstRect(forCharacterRange:actualRange:)、
NSTextInputContext、NSTextView、NSString，微软 Edit Controls、WM_GETTEXT、EM_GETSEL、EM_GETPASSWORDCHAR、
EM_SETSEL、EM_REPLACESEL。`calls/edit.rs` 只在焦点为本线程普通 Unicode EDIT 时同步正文和选区。
AppKit 在主线程处理组合和替换，按现有插入符放候选框，`cocoa/edit.rs` 用提交前后两份正文算 UTF-16 范围，
避免拆开代理对，按选区区分重复字。交回窗口线程时重新核对焦点、可写性和原文，再一次替换，可撤销。
不接密码、只读、禁用、ANSI、自绘、RichEdit 和超过 1,048,576 个 UTF-16 单位的正文。只测了文字算法，没打开面板、听写或输入法。

### 6　深浅色

Apple NSApplication.effectiveAppearance、KVO、NSAppearanceCustomization.appearance。微软 WM_SETTINGCHANGE、
UISettings.ColorValuesChanged、UISettings.GetColorValue、UIColorType、ITypedEventHandler.Invoke。
首窗和第一次读偏好键都能启动原有观察。实际亮暗变了先更新 AppsUseLightTheme，再在窗口线程同步给 UTF-16 的
`ImmersiveColorSet`，返回后释放。这个串按本题要求，真机顺序留给下面的题。原生标题栏继承应用外观。
颜色另有 [uicolor.cpp](../../tools/nt-answers/uicolor.cpp)，feel.c 没有问颜色。
按[补丁 0322 记录的真机结论](../../base/wine-patches/0322-color-events.patch)，只改应用主题键就有事件，
不用等广播。单线程和多线程套间都在别的线程回调，事件参数为空，回调里可以退订，重复退订也成功。
0322 用 RegNotifyChangeKeyValue 和线程池等值变化，保住来源和处理器的引用，放锁以后调用。
仓库里没有这道题的原始输出。设置广播和 WinRT 事件的相对先后等答案。没有重画自绘标题栏或替全部控件换肤。

### 7　程序坞和窗口切换

Apple NSApplicationDelegate.applicationDockMenu(_:)、NSMenuItem、NSWindow.isMiniaturized 和《Mac 键盘快捷键》，
微软 Window Styles、Extended Window Styles、ShowWindow、SetForegroundWindow。
`calls/dock.rs`、`cocoa/dock.rs` 共用本进程可激活的顶层窗口。排除子窗、隐藏、禁用、工具窗和不可激活窗口。
菜单勾当前窗口，点击按窗口对象和句柄复核，可还原最小化窗口。⌘ 加反引号按固定句柄顺序循环，Shift 反向，跳过最小化。
正在建窗口拿不到表时，这次菜单可能没有自定义项。不跨进程合并。

### 第三批无窗口实录

本次构建、测试都在克隆里。下面从仓库根目录重跑，用新的临时目录。`nice` 每次调优先级都报
`nice: setpriority: Operation not permitted`。优先级没改成，没提权、没改用别的办法。命令本身继续运行并返回了下列结果。
没有跑会拿外部依赖、另选构建目录的全仓脚本。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=4
export MAKEFLAGS="-j 4" CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1
D="$CARGO_TARGET_DIR"
mkdir -p "$D"
export KEAINIE_HOME="$(mktemp -d "$D/third.XXXXXX")"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/env/prefix" TMPDIR="$KEAINIE_HOME"
export KEAINIE_BASE_PASTEBOARD="third-${KEAINIE_HOME##*/}"
(
    cd base || exit 1
    nice cargo fmt --all --check
    nice cargo clippy --offline --locked -j 4 -p base-host -p base-nt --lib --tests --features named-board -- -D warnings
    nice cargo clippy --offline --locked -j 4 -p base-host -p base-nt --lib --tests --features named-board --target x86_64-apple-darwin -- -D warnings
    nice cargo test --offline --locked -j 4 -p base-host -p base-nt --lib -- files::places:: drives_given_by_the_environment trackpad:: mac_input:: power:: timer:: wait:: cocoa::sleep:: clock:: cocoa::media:: calls::hook:: cocoa::edit:: cocoa::macfeel:: queue:: dock::
    nice cargo test --offline --locked -j 4 -p base-host --target x86_64-apple-darwin --test windows --test user_callbacks
    nice cargo build --offline --locked -j 4 -p base-host --lib --bin keainie-base --target x86_64-apple-darwin
)
B="$D/x86_64-apple-darwin/debug/keainie-base"
otool -L "$B" "${B%/*}/libbase_host.dylib"
bash -n scripts/build-wine.sh
for a in x86_64 i686; do
    nice "$a-w64-mingw32-gcc" -Wall -Werror -O1 -static -municode tools/nt-answers/macfeel3.c -o "$D/macfeel3-$a.exe" -lcomdlg32 -lole32 -luuid -lgdi32 -ladvapi32 && echo "$a macfeel3 OK"
done
git diff --check
```

两次 Clippy、格式、脚本语法、ShellCheck 和差分空白检查通过。选跑库测试 33 + 48，x86_64 两个测试文件全跑 11 + 50。
下列是最后一次输出节选。两个顶层窗里一个隐藏，台子从输入线程发，检查两个顶层窗依次收到 4、18、7、设置变化，子窗没有。
它还查后台没输出时不收、报有输出时一对 B3 和一个命令 14。电源题从 0321 的输入记录进系统调用，关句柄以后只剩线程要的那一位。
台子没有调用真实 AppKit、媒体会话和 IOKit。

```text
nice: setpriority: Operation not permitted
    Finished `dev` profile [unoptimized] target(s) in 11.24s
    Finished `dev` profile [unoptimized] target(s) in 11.98s
test calls::dock::hidden_disabled_and_tools_stay_out ... ok
test calls::trackpad::axes_momentum_and_pages_do_not_double_count ... ok
test calls::trackpad::short_moves_accumulate_and_a_reversal_returns_to_scroll ... ok
test cocoa::sleep::automatic_before_interactive ... ok
test cocoa::media::no_background_listener_without_output ... ok
test cocoa::dock::cycles_all_and_wraps_both_ways ... ok
test cocoa::edit::selection_and_composition_are_utf16 ... ok
test cocoa::macfeel::tests::appearance_is_an_application_preference ... ok
test files::places::only_selected_fixed_drives_are_places ... ok
test result: ok. 33 passed; 0 failed; 0 ignored; 0 measured; 560 filtered out; finished in 0.07s
test timer::tests::sleep_only_advances_wall_deadlines ... ok
test power::tests::states_follow_windows ... ok
test result: ok. 48 passed; 0 failed; 0 ignored; 0 measured; 919 filtered out; finished in 0.07s
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
test stage_command_reaches_hook_hotkey_state_and_raw_input ... ok
test stage_macfeel_broadcasts_and_media ... ok
test stage_power_request_ends_with_the_handle ... ok
test result: ok. 50 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 27.91s
    Finished `dev` profile [unoptimized] target(s) in 0.03s
```

`otool -L` 的外部库行，先是命令行，再是宿主库。没有直接链接 AppKit、MediaPlayer、Core Audio、IOKit。
这只查了直接依赖，没有量冷启动耗时，也没跟踪运行时动态装载。`du -sm target-cx` 得 702，含前两批的产物。

```text
	/usr/lib/libiconv.2.dylib (compatibility version 7.0.0, current version 7.0.0)
	/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1359.40.3)
	/usr/lib/libobjc.A.dylib (compatibility version 1.0.0, current version 228.0.0)
	/usr/lib/libiconv.2.dylib (compatibility version 7.0.0, current version 7.0.0)
	/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1359.40.3)
```

补丁 0321（电源请求）、0322（颜色通知）只随 `KEAINIE_BASE=1` 构建。交来时是一份改源码的脚本，收的时候在真源码上跑出来，
换成了平常的差异：对不上当场报错，不多一层。

### 沙盒外的题

**真 Windows**。分别运行 `macfeel3-x86_64.exe` 和 `macfeel3-i686.exe`，两个窗口关完退出。只输入测试文字，日志会列出编辑框的 UTF-16。
请带回系统版本、位数和输出。尤其想知道切换时设置消息的参数、两窗收到的顺序，
挂两个定时器以后手动睡过 30 秒的触发顺序。F5 是底座实验开关，真 Windows 只需记录原始增量。
可另外核对从系统设置切换外观时的广播与 UISettings 回调次序。
同一个 .c 带可选的 C++/WinRT 投影分支，本机没 Windows SDK，没编过这条。可在 Windows 的开发者命令提示符下编，启动后 60 秒内切两次外观，等它退出。

```bat
cl /nologo /TP /std:c++17 /EHsc /utf-8 /DMACFEEL_COLORS tools\nt-answers\macfeel3.c /Fe:colors.exe /link windowsapp.lib user32.lib
colors.exe
```

**Mac 桌面手测**。只由维护者在沙盒外执行。沿用上面无窗口实录的全新临时目录和构建结果。
将带新补丁的底座运行时备在 `cx-things/rt`。先造两个空的测试夹，两边均已固定共享。不会用个人目录。
下列最后一段会开窗口，关掉两扇再跑另一种位数。

```bash
E="$KEAINIE_HOME/env"
P="$KEAINIE_BASE_HOME"
RT="$PWD/cx-things/rt"
N="$RT/lib/wine/x86_64-windows/ntdll.dll"
mkdir -p "$P/dosdevices" "$P/drive_c/test" "$E/.keainie-shares" "$D/文 稿-$$" "$D/下载-$$"
ln -s "$D/文 稿-$$" "$E/.keainie-shares/S"
ln -s "$D/下载-$$" "$E/.keainie-shares/T"
ln -s ../../.keainie-shares/S "$P/dosdevices/s:"
ln -s ../../.keainie-shares/T "$P/dosdevices/t:"
for a in x86_64 i686; do
    test -f "$N" || break
    cp "$D/macfeel3-$a.exe" "$P/drive_c/test/"
    (cd "$P/drive_c/test" && env -u KEAINIE_BASE_HEADLESS -u KEAINIE_BASE_STAGE KEAINIE_BASE_RT="$RT" nice "$B" --ntdll-start "$N" "$PWD/macfeel3-$a.exe")
done
```

1. F2 打开、F3 另存为、F4 COM 文件框。看此电脑里 S、T 两盘的卷名，点进后退、改窗口大小。默认环境不应列出未共享的 Mac 目录。
2. 在横条中间和两端斜滚、纯横滑、松手，切自然滚动。F5 切普通消息细分，比较 h、v 和 command，整格时小幅滚多次才能凑一格。
3. 先确保 F7、F9 都没保亮，再 F6 同时设两个 30 秒定时器，手动休眠超过 30 秒后唤醒。绝对的应已到期，相对的还要等剩下的运行时间。
   F7 测请求并保持屏幕，再按关句柄。F9 切线程保持和清除。另开终端 `pmset -g assertions` 对照开、撤和退出后的状态。
4. 前后台分别按播放暂停、上一首、下一首。题本身不播放，后台有输出还要在合法持有的播放程序里单测。
5. 点 EDIT，选中中间的表情和汉字，用 Ctrl-Cmd-空格换成带肤色的组合表情，听写改词，中文候选提交。F8 核对正文、选区，试撤销和中途切焦点。
6. 亮暗各切一次，看两个窗口的 setting、标题栏和重画。用同一份 colors.exe 在新底座上再跑一次比较回调。
7. 程序坞右键点另一扇、缩小再点、菜单开着时关窗，⌘ 加反引号和加 Shift 来回切。再开对话框，检查不会切到被禁用的主人。
