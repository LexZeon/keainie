# 在 Mac 上用 Windows 程序，2026-12-27

第 1 项过了无窗口测试。第 2 项的格式转换过了，实板第一步拿不到 `changeCount`，停在这里。
没有开窗口、碰通用剪贴板、运行用户的软件，也没有拿到真 Windows 的新答案。
按交付顺序，第 3、4 项的[拖入和拖出](drop.md)和第 5 项的普查、捏合缩放、深色模式、打开网址都还没做。

## Command 到了哪里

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

## 剪贴板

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

| 样本 | Mac 到 Windows，离线 | Windows 到 Mac，离线 | 命名板 |
|---|---|---|---|
| 中文换行、表情、长文本 | UTF-16、CRLF、末尾零逐字节通过 | 恢复 UTF-8 和换行通过 | 第一项尚未写入 |
| 网页、RTF | HTML Format、Rich Text Format 通过 | 网页内容和 RTF 字节通过 | 未到 |
| PNG、TIFF、半透明绿和不透明红 | ImageIO 解码、PNG 原字节、DIBV5 透明度、DIB 白底通过 | PNG 原字节、DIBV5 转 TIFF 通过，普通 DIB 像素单测通过 | 未到 |
| 同时有 PNG 和 TIFF 的模拟截图 | 两种 DIB 和注册 PNG 格式通过 | 各格式分开测，未做真截图 | 未到 |
| 单文件、两文件、文件夹 | 已映射 W 盘，CF_HDROP 的文件名和次序通过 | 还原测试目录中的路径通过 | 未到 |

文件清单按[微软 DROPFILES](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/ns-shlobj_core-dropfiles)处理。
任一项无法表示就不交残缺的清单。没有因为读剪贴板而自动共享整个父目录。访达里尚未映射到环境的路径仍是缺口。

## 本轮输出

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

上面忽略的实板测试单独跑过一次。第一次问命名板就拿不到编号，没有换通用板或重试。输出只说明这一回读不到，不能据此确定是哪一层拒绝。
后来加了对粘贴快照、发布后编号和整批清单的断言，实板部分仍待跑。

```text
running 2 tests
test calls::clipboard::matrix::named_board_both_ways ... 板 org.keainie.macfeel-cx-67500
Error: "命名板没有 changeCount"
FAILED
test calls::clipboard::matrix::pixels_survive_image_io_and_dib ... ok

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 559 filtered out; finished in 0.04s
```

从仓库根目录开一段新终端会话。下面给这一次单独起名，只补跑命名板。测试本身遇到通用板会拒绝。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=4
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/macfeel.XXXXXX")"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base" TMPDIR="$KEAINIE_HOME"
export KEAINIE_BASE_PASTEBOARD="macfeel-${KEAINIE_HOME##*/}"
(cd base && nice cargo test --offline --locked -j 4 -p base-host --lib calls::clipboard::matrix::named_board_both_ways -- --ignored --test-threads=1 --nocapture)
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

## 工作区检查

底座的 `cargo fmt --all --check`、`git diff --check` 和本页本地链接检查通过。构建和本轮临时文件合计 `468M`。
最后把本轮的临时目录收进 target-cx 后，同一条命令里 Git 查询临时目录有下面的警告，Git 仍输出了工作区状态。没有提权或另找目录重试。

```text
git: warning: confstr() failed with code 5: couldn't get path of DARWIN_USER_TEMP_DIR; using /tmp instead
```

## 沙盒外补跑（2026-12-27）

自己起名的板、两边真的 `NSPasteboard`：`named_board_both_ways` 过，0.71 秒。文字（中文、表情、很长的）、`public.html`、`public.rtf`、`public.png`、带透明度的 PNG 和 TIFF（格式 8、17）、
仿的系统截图、一个和两个文件、一个文件夹，两个方向都对。系统在后台线程上要求兑现时说了一句 `synchronous promise fulfillment requested from a background thread`，内容照样到，记一笔。
真手按 Cmd-V 会不会弹「允许粘贴」还没看。

