# 中文输入：Mac 的输入法在 Windows 程序里（B95）

本机实测，2026-12-12。M2 Max，macOS 27.2.1，系统自带的简体拼音，k6 运行时，Retina 开、DPI 192。
探针是 [`tools/ime-probe`](../../tools/ime-probe/probe.c)：一个 Windows 程序按几种常见做法接输入法，
[`ime-keys.m`](../../tools/ime-probe/ime-keys.m) 只给这个程序发按键，再比较前后多出来的浮动窗口，读出候选窗口的位置（不截屏）。

## 结论
**能打中文，按键也不会漏给程序；毛病在候选窗口的位置**，很多程序的候选窗口会跑到屏幕左上角。

| 项目 | 结果 |
|---|---|
| 打「nihao」选字上屏 | 编辑框、自己画界面的程序、不处理输入法消息的老程序，都收到「你好」 |
| 拼音没选完时，字母有没有漏给程序 | 没有，程序看到的都是 `VK_PROCESSKEY`（表示被输入法吃掉了） |
| 程序关掉输入法（`ImmAssociateContext` 传 NULL，多数游戏不打字时这样做） | 字母原样给程序，中文输入法开着也不影响 |
| 退格删拼音、Esc 取消、回车上屏原字母 | 和 Mac 程序里一样 |

## 候选窗口的位置
光标的实际位置是 426～428,353～372（点）。

| 程序怎么告诉输入法光标在哪 | 候选窗口 |
|---|---|
| 标准编辑框（显示着的系统光标） | 409,385，在光标正下方，正确 |
| 得到焦点时就调 `ImmSetCompositionWindow` | 408,366，看着对，其实是下面第 1、5 条的误差凑巧抵消 |
| 组字开始时才调 `ImmSetCompositionWindow` | 5,329：横向在屏幕最左边 |
| 只调 `ImmSetCandidateWindow` | 5,30：屏幕左上角 |
| 系统光标移动过但没显示 | 5,30：屏幕左上角 |
| 什么都不说的老程序 | 5,30：屏幕左上角 |

读 Wine（CrossOver 26.3.0 的 LGPL 源码）找到的原因：
1. **窗口内的偏移没有跟着 DPI 放大**。`set_ime_composition_rect`（win32u/input.c）把窗口原点换成了屏幕的真实像素，程序给的坐标却还是
   它自己的单位。不声明 DPI 的程序在 Retina 下只算了一半。日志里的 816,646 正好是「原点 388,293 × 2 + 光标 40,60 × 1」。
2. `ImmSetCandidateWindow` 只记下来，没有告诉 Mac 驱动（imm32/imm.c）；系统光标没显示时也不告诉（`NtUserSetCaretPos`）。
3. 程序什么都没说时，用的是初始值 0,0。真 Windows 会放在窗口附近，具体规则没查。
4. 第一个字母送进输入法时，macOS 马上就问位置，那时程序还没收到「开始组字」。后来位置变了，驱动没有通知 macOS
   （`macdrv_SetIMECompositionRect` 只存值）。横向一直停在左边，推断是输入法只在开头取一次，没证实。
5. 存的是屏幕坐标，程序报完以后窗口再移动就过时了。

上游 Wine 主分支（2026-12-12）的 `ImmSetCompositionWindow` 和 `set_ime_composition_rect` 也只有这两个入口，没有逐行比过其他部分。

## 改法（补丁 0011，2026-12-13 在 Wine 里跑过：没过关）
win32u 记住程序最后说的位置，每个按键送给输入法之前重新算一次（[ADR 0134](../adr/0134-ime-position-before-each-key.md)）。照下面验证，全对才进 k8。
**2026-12-13 实测**（ADR 0134「实测：Wine 里」）：没有哪种再跑到屏幕角落，但 `comp`、`cand`、`caret` 偏到光标左上方 36 点，
`custom`、`plain` 在光标下面 130 点，`comp` 比补丁前差。下一步看补丁送给 macOS 的矩形。

| 做法 | 现在 | 应该变成 |
|---|---|---|
| `edit` | 光标正下方 | 不变 |
| `comp` | 408,366（碰巧看着对） | 光标正下方，横向差不超过 30 点 |
| `custom` | 横向在屏幕最左边 | 第二次组字起在光标正下方；第一次看 macOS 跟不跟着挪 |
| `cand`、`caret` | 屏幕左上角 | 光标正下方 |
| `plain` | 屏幕左上角 | 窗口左下角旁边 |
| `off` | 字母原样给程序 | 不变 |

每种再各试一次：打字前把窗口拖走；DPI 96 和 192。

macOS 那一边用 `ime-position` 单独测（不经过 Wine）：什么时候来问位置，位置变了候选窗口跟不跟着挪。
2026-12-13 测了前 3 种（[ADR 0134](../adr/0134-ime-position-before-each-key.md)「实测」）：**候选窗口的横向位置定在一次组字的第一次问**，
之后说「变了」只会竖着挪。第一个字的位置答错，整次组字候选窗口都横在屏幕最左边。

## 影响谁
- SDL 写的游戏（源码 `SDL_windowskeyboard.c`）两种都调用，受第 1、4、5 条影响。
- 现在的 Chromium 主分支里只剩 TSF（另一套文字服务接口），没有 IMM32 的代码；在 Wine 里会落到哪一类**还没测**，准备用官方 Electron 测。

## 还没测
- 32 位程序：试了五次都没有结果。程序自己以为在前台（`GetForegroundWindow` 是它），可是 macOS 的前台不是它，送按键的工具就停了。
  64 位的同一个程序没有这个问题。32 位的经过 `start.exe /exec` 启动，是不是这个原因还没查。
- Chromium、Electron 界面，真实游戏的聊天框，其他输入法（五笔、日文、第三方），麦克风。

## 怎么重跑
```bash
tools/ime-probe/build.sh
```
自动跑几种做法（等电脑空下来、每种之间有人动就停，结果在第二个参数的文件夹里）：
```bash
tools/ime-probe/run-modes.sh <环境> <结果文件夹> edit comp custom cand caret plain off
```
手动跑：
用 Keainie 打开 `target/ime-probe/ime-probe-x86_64.exe <模式> 20`，再对它的进程号运行
`target/ime-probe/ime-keys <进程号> nihao :wait :show :space`。先把 Mac 的输入法切到简体拼音，终端程序要有「辅助功能」权限；目标不是探针、或者窗口不在前台时，它不发按键。

测 macOS 那一边：30 秒没人动电脑以后运行，约 20 秒自己结束。
```bash
open -W --stdout target/ime-probe/position.txt target/ime-probe/ime-position.app
```

## 底座输入法

2026-12-27。两种位数的小程序都能从 Cocoa 输入客户的方法收到组字和上字，包括只收 WM_CHAR 的窗口和真正实现 ITextStoreACP 的文本库。**尚未用 Mac 输入法实打**，也没在大型应用里验证。见 [ADR 0337](../adr/0337-base-ime.md)。

### 怎么分辨成没成

微软「Input Method Manager」「WM_IME_COMPOSITION」「WM_IME_CHAR」和 Apple「NSTextInputClient」是两端的依据。先看窗口过程收到什么，再在回调里取文字。只看到组字消息、没读到字，或默认过程又插了一遍，都算失败。TSF 看「ITfDocumentMgr」「ITextStoreACP」「ITfContextOwnerCompositionSink」要求的写锁、内容、范围，单看创建对象成功不能算数。

这次在本机工作目录的 372cea91 上改。用给定的 Wine 11.0 源码和底座运行树，单独编了 i386、x86_64 的 imm32、msctf。把 0301、0340、0341 依次打到五份干净源文件，再跟本次构建用的文件逐个 cmp，全相同。没有下载、安装或替换系统运行时。没另查机型、系统小版本和全机负载。部分功能复测与编译重叠，最后的计时单独跑。

- [ime.c](../../tools/nt-answers/ime.c) 无参数问 Win32 公共接口，隐藏顶层窗口，自己结束。**只有这一份给真 Windows 跑**。
- 同一程序有参数的模式供[台子脚本](../../tools/nt-answers/ime-stage.py)用。在虚拟桌面上创建可见窗口，Mac 没有窗口。脚本等到窗口报出焦点和句柄才送命令。在 KEAINIE_HOME 下按次留 result、out 和 err。
- 台子从注册给 AppKit 的三个方法实现进，传空接收者，使用 Foundation 的 NSString。和实键共用 UTF-16 回调、输入线程、钩子之后的分派、窗口线程和 PE。跳过了 NSEvent、真正的 NSTextView 和输入法选词。台子的每条变化模拟一次按键，实键的多个同步变化合在一键里。
- 只在本目录用离线构建。下面的 RT 是含这两份新补丁的独立底座运行树，旧包不能验证 TSF。构建 Wine 的已有工作树中用 `nice make -j 4 dlls/imm32/all dlls/msctf/all`。本次只重编这两项，没做整包构建。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/ime-home.XXXXXX")"
export KEAINIE_BASE_RT="$PWD/target-cx/ime/rt" KEAINIE_BASE_LANG=zh-CN
B="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base-static"
NT="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
nice cargo build -j 4 --offline --manifest-path base/Cargo.toml --target x86_64-apple-darwin --bin keainie-base-static
nice cargo test -j 4 --offline --manifest-path base/Cargo.toml --target x86_64-apple-darwin -p base-nt --lib -- imc:: queue::tests::
nice cargo test -j 4 --offline --manifest-path base/Cargo.toml --target x86_64-apple-darwin -p base-host --lib -- cocoa::edit:: calls::stage:: mac_input::
nice cargo clippy -j 4 --offline --manifest-path base/Cargo.toml --target x86_64-apple-darwin -p base-nt -p base-host --all-targets -- -D warnings
nice cargo fmt --manifest-path base/Cargo.toml --all --check
for arch in x86_64 i686; do
    exe="$CARGO_TARGET_DIR/ime-$arch.exe"
    nice make -j 4 -f - <<MAKE
all:
	${arch}-w64-mingw32-gcc -Wall -Wextra -Werror -O2 tools/nt-answers/ime.c -o "$exe" -limm32 -lole32 -luuid
MAKE
    "$B" --ntdll-start "$NT" "$exe"
    python3 -I -B tools/nt-answers/ime-stage.py "$B" "$NT" "$exe"
done
```

### 问真 Windows 的一份

在 x64、x86 的开发者终端各编一次，建议用 `cl /std:c11 /utf-8 /O2 tools\nt-answers\ime.c user32.lib imm32.lib ole32.lib uuid.lib`，单跑 `ime.exe`，留完整 stdout 和系统语言。这里用 MinGW 编过，没有用 MSVC 或真 Windows 跑过。没装中文输入法时接口拒绝也请保留。

1. 隐藏窗口的默认上下文、打开状态、转换和句子模式各是什么？显式打开后读回来怎样？
2. CFS_POINT、CFS_EXCLUDE 设完能否读回？解除关联、IACE_DEFAULT 恢复以后是否回到同一上下文？
3. SCS_SETSTR 写入 ni，组字、属性、子句、光标和改动起点是什么？CPS_COMPLETE、CPS_CANCEL 返回前同步发哪些消息，返回后还读得到哪个串？

以下是**底座**无参数输出。小程序只记这几个调用期间的同步消息，此模式不抽取异步 WM_CHAR。

```text
context=1 open=0 conversion=1/0/0
open=1/1
composition=1/1/2/21/34
candidate=1/1/80/51/60/72
msg=010d w=0000 l=00000000
msg=010f w=006e l=000001b8 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=2 100=0
set=1 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=2 100=0
msg=010f w=006e l=00001800 800=4/6e006900 1000=8/0000000002000000
msg=0286 w=006e l=00000001
msg=0286 w=0069 l=00000001
msg=010e w=0000 l=00000000
notify=complete/1 8=0/ 800=0/
msg=010d w=0000 l=00000000
msg=010f w=006e l=000001b8 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=2 100=0
set=1 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=2 100=0
msg=010e w=0000 l=00000000
notify=cancel/1 8=0/ 800=0/
off=1/0
restore=1/1
```

### 只在底座上跑的一份

台子发 `compose n`、`compose ni 1`、`commit 你😀`、`compose あ`、`uncompose`、`commit 한`。光标是 UTF-16 下标，省略时在末尾。消息号、参数和标志用十六进制，长度用十进制，斜线后是内存里的字节。0100 是按键，010d、010f、010e 是开始、变化、结束，0286 和 0102 是输入法字符和普通字符。

```text
ready=870020 acp=936 focus=1 target=870020
msg=0100 w=00e5 l=00000001
msg=010d w=0000 l=00000000
msg=010f w=006e l=000001b8 8=2/6e00 10=1/00 20=8/0000000001000000 80=1 100=0
msg=0100 w=00e5 l=00000001
msg=010f w=006e l=000001b8 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=1 100=1
msg=0100 w=00e5 l=00000001
msg=010f w=4f60 l=00001800 800=6/604f3dd800de 1000=8/0000000003000000
msg=0286 w=4f60 l=00000001
msg=0286 w=d83d l=00000001
msg=0286 w=de00 l=00000001
msg=010e w=0000 l=00000000
msg=0102 w=4f60 l=00000001
msg=0102 w=d83d l=00000001
msg=0102 w=de00 l=00000001
msg=0100 w=00e5 l=00000001
msg=010d w=0000 l=00000000
msg=010f w=3042 l=000001b8 8=2/4230 10=1/00 20=8/0000000001000000 80=1 100=0
msg=0100 w=00e5 l=00000001
msg=010e w=0000 l=00000000
msg=0100 w=00e5 l=00000001
msg=010d w=0000 l=00000000
msg=010f w=d55c l=00001800 800=2/5cd5 1000=8/0000000001000000
msg=0286 w=d55c l=00000001
msg=010e w=0000 l=00000000
msg=0102 w=d55c l=00000001
```

在只处理普通字符的窗口取到下面四个单元。标准 EDIT 读回的前三个单元也相同。

```text
msg=0102 w=4f60 l=00000001
msg=0102 w=d83d l=00000001
msg=0102 w=de00 l=00000001
msg=0102 w=d55c l=00000001
edit=3/4f60d83dde00
```

#### 两份 PE 改变了什么

同一个程序建立线程管理器和文档，推入以自己为文本库的上下文，设焦点。文本库拒绝锁外写入。先用原有运行树送 `compose ni` 和 `commit 你`。已登记接收器，没拿到写锁，走了 IMM。

```text
tsf=00000000 sink=1
ready=100a0 acp=936 focus=1 target=100a0
msg=0100 w=00e5 l=00000001
msg=010d w=0000 l=00000000
msg=010f w=006e l=000001b8 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=2 100=0
msg=0100 w=00e5 l=00000001
msg=010f w=4f60 l=00001800 800=2/604f 1000=8/0000000001000000
msg=0286 w=4f60 l=00000001
msg=010e w=0000 l=00000000
msg=0102 w=4f60 l=00000001
```

换两份 PE，跑上面六条。要求写锁的标志是 7。store 每行先记替换范围，再记替换后的全文。owner 从 ITfCompositionView 取 ITfRangeACP 的起点和长度。可以看到第三格以后临时插入的假名在取消时撤回，韩文接着写入，窗口过程没再收到一份结果字。

```text
tsf=00000000 sink=1
ready=890020 acp=936 focus=1 target=890020
msg=0100 w=00e5 l=00000001
owner=start/0/0/00000000
store=0,0/006e
owner=update/0/1/00000000
ext=1,1/209,222
lock=7/00000000
msg=0100 w=00e5 l=00000001
store=0,1/006e0069
owner=update/0/2/00000000
ext=1,1/209,222
lock=7/00000000
msg=0100 w=00e5 l=00000001
store=0,2/4f60d83dde00
owner=end/0/3/00000000
ext=3,3/225,222
lock=7/00000000
msg=0100 w=00e5 l=00000001
owner=start/3/0/00000000
store=3,3/4f60d83dde003042
owner=update/3/1/00000000
ext=4,4/233,222
lock=7/00000000
msg=0100 w=00e5 l=00000001
store=3,4/4f60d83dde00
owner=end/3/0/00000000
ext=3,3/225,222
lock=7/00000000
msg=0100 w=00e5 l=00000001
store=3,3/4f60d83dde00d55c
ext=4,4/233,222
lock=7/00000000
```

#### 三个 ANSI 窗口

分别在 zh-CN、ja-JP、ko-KR 进程里跑，打印 GetACP，使用 PeekMessageA、DispatchMessageA、DefWindowProcA。下列是三次的摘录。WM_IME_CHAR 收一个合在一起的双字节值，WM_CHAR 分两次到。

```text
ready=8a0020 acp=936 focus=1 target=8a0020
msg=010f w=4f60 l=00001800 800=2/c4e3 1000=8/0000000002000000
msg=0286 w=c4e3 l=00000001
msg=0102 w=00c4 l=00000001
msg=0102 w=00e3 l=00000001
ready=8b0020 acp=932 focus=1 target=8b0020
msg=010f w=3042 l=00001800 800=2/82a0 1000=8/0000000002000000
msg=0286 w=82a0 l=00000001
msg=0102 w=0082 l=00000001
msg=0102 w=00a0 l=00000001
ready=8c0020 acp=949 focus=1 target=8c0020
msg=010f w=d55c l=00001800 800=2/c7d1 1000=8/0000000002000000
msg=0286 w=c7d1 l=00000001
msg=0102 w=00c7 l=00000001
msg=0102 w=00d1 l=00000001
```

#### 开关、位置和默认窗口

解除关联、ImmDisableIME、显式关闭、密码框和 RIDEV_NOLEGACY 都没收到组字。再投 `key 41`，前三个收 a，密码框长度变 1，禁止传统键盘消息的测试没有普通字符。重新打开能收「好」。组字 ni 后程序自己要求完成得到 ni，取消或切到子窗口只结束一次，没上字。

显式关闭

```text
ready=8e0020 acp=936 focus=1 target=8e0020
msg=0100 w=0041 l=001e0001
msg=0102 w=0061 l=001e0001
```

完成

```text
ready=940020 acp=936 focus=1 target=940020
msg=0100 w=00e5 l=00000001
msg=010d w=0000 l=00000000
msg=010f w=006e l=000001b8 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=2 100=0
msg=010f w=006e l=00001800 800=4/6e006900 1000=8/0000000002000000
msg=0286 w=006e l=00000001
msg=0286 w=0069 l=00000001
msg=010e w=0000 l=00000000
finish=1
msg=0102 w=006e l=00000001
msg=0102 w=0069 l=00000001
```

取消

```text
ready=950020 acp=936 focus=1 target=950020
msg=0100 w=00e5 l=00000001
msg=010d w=0000 l=00000000
msg=010f w=006e l=000001b8 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=2 100=0
msg=010e w=0000 l=00000000
finish=1
```

换焦点

```text
ready=960020 acp=936 focus=1 target=960020
msg=0100 w=00e5 l=00000001
msg=010d w=0000 l=00000000
msg=010f w=006e l=000001b8 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=2 100=0
msg=010e w=0000 l=00000000
```

微软「CANDIDATEFORM」「COMPOSITIONFORM」「SetCaretPos」「ITextStoreACP::GetTextExt」用了两种坐标。客户区的点随窗口走，文本库直接给屏幕矩形。窗口原点 (100,150)，插入符 (9,10)，组字点 (21,34)，候选点 (51,60)，排除区域纵向 56 到 72。CFS_EXCLUDE 把候选点横坐标和排除区的上下沿交给 AppKit 作定位参考。台子返回左、上、右、下。模拟两倍屏，逐次检查设置线程 DPI 感知成功，读回相符。四种模式各自建窗和查询，结果相同，未覆盖跨线程混合感知或外接屏。

| 位置 | 不感知 | 系统 | 每屏 | 每屏第二版 |
|---|---|---|---|---|
| 插入符 | ime 109 160 111 178 | ime 109 160 111 178 | ime 109 160 111 178 | ime 109 160 111 178 |
| CFS_POINT | ime 121 184 122 185 | ime 121 184 122 185 | ime 121 184 122 185 | ime 121 184 122 185 |
| CFS_CANDIDATEPOS | ime 151 210 152 211 | ime 151 210 152 211 | ime 151 210 152 211 | ime 151 210 152 211 |
| CFS_EXCLUDE | ime 151 206 152 222 | ime 151 206 152 222 | ime 151 206 152 222 | ime 151 206 152 222 |
| GetTextExt | ime 217 222 219 240 | ime 217 222 219 240 | ime 217 222 219 240 | ime 217 222 219 240 |

程序清掉 ISC_SHOWUICOMPOSITIONWINDOW 并自己吃掉组字时，默认窗口不可见。另一次用 CFS_POINT，刚建时看到过 1×1，等首次绘制后取到指定位置。以下是台子的窗口表，末列前的 0 或 1 表示是否可见。早期 EDIT 试跑还看过 510×641；复跑的取样时刻没看到这扇窗口，不能据此断定显示正常。

```text
window 770024 0 0 1 1 0 [Wine IME]
window 800024 121 184 12 16 1 [Wine IME]
window 80026 100 150 510 641 1 [Wine IME]
```

### 普通键耗时

在上述台子脚本末尾加 `bench`，改前改后交替三轮。同一套 PE、同一个 64 位探针，换原先留的底座可执行文件和这次的文件。每轮 500 次 `key 41`，两次间隔用 `wait 3`。窗口过程刚进 WM_KEYDOWN 时累加 GetTickCount 减 GetMessageTime，没消息时 Sleep(1)。计时从输入消息的时间戳开始，不含真实按键到 AppKit、输入源判断、handleEvent 的开销，毫秒时钟只适合看许多次的均值。

每两行先改前后改后。

```text
keys=500 sum_ms=232
keys=500 sum_ms=315
keys=500 sum_ms=264
keys=500 sum_ms=284
keys=500 sum_ms=377
keys=500 sum_ms=141
```

改前 873 / 1500 = 0.582 ms，改后 740 / 1500 ≈ 0.493 ms。轮间波动比差值大。更早一版在合并回调前的三轮分别为 347、236、347 ms 和 374、298、284 ms，平均 0.620 和 0.637 ms。最早单跑旧版还量到 174 ms，没有成对比较。两个方向都出现过，不能认定实键变快或美式键盘开销接近零。

### 检查和限制

定向单测原始结果和两种位数各 33 次台子检查的末尾（先 64 位后 32 位）。

```text
test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 945 filtered out; finished in 0.00s
test result: ok. 23 passed; 0 failed; 0 ignored; 0 measured; 681 filtered out; finished in 0.01s
exclude zh-CN 2 4 ime-297uvdl9 exit 0
tsf zh-CN 2 4 ime-0gqflbvf exit 0
通过
exclude zh-CN 2 4 ime-wp7j3c88 exit 0
tsf zh-CN 2 4 ime-5jp9pixk exit 0
通过
```

编译均经 nice，沙盒拒绝调整优先级，命令自身继续运行并返回成功。底座还报告跨进程放句柄受限，停在这两项，没提权、没换途径。下面是原话。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

做了两个 crate 的定向单测、Clippy、格式检查、Objective-C 语法检查和两种位数的台子测试。没有做全仓检查、跨进程、系统安装或任何有声有窗口的试跑。

### 还差什么

- 现在一串是一个子句，属性全为 ATTR_INPUT。没转出日文多段转换、读音、目标段着色。ImmGetConversionStatus 读 PE 里的值，没有和 Mac 输入源的全半角、假名模式双向同步。显式关闭会挡住新输入，刚换输入源时打开状态的通知还要对答。
- TSF 的测试程序确实调用 ITfThreadMgr、ITfDocumentMgr、ITextStoreACP，但只覆盖同一窗口、同步可写的纯文本。异步锁、弹出文档再切回、子视图窗口不同、组字途中突然拒绝写入、撤销时恢复原选区内容，以及程序用 ImmNotifyIME 收掉 TSF 标记都没做全。没跑 Chromium、Electron、火狐、WPF 或游戏。
- 对应窗口的 TSF 矩形和第 0 个候选表共用一个位置，最后一次更新为准。没做多个候选表和任意形状避让。屏幕矩形能否避开正文由 Mac 输入法决定。不能由台子的数值推出实际显示正确。上面 B95 的实测表明，简体拼音可能只在第一键取横坐标。当前 GetTextExt 是写入时取的，第一键之前只有插入符或程序事先给的位置，还要测只在开始组字以后才报位置的窗口。
- 拦下了 RIDEV_NOLEGACY，普通原始键盘登记和 DirectInput 没有一律禁用。仅凭登记未必知道程序在聊天还是操作游戏。请用真实游戏确认获取和释放键盘的边界，不能按程序名关输入法。
- 按键被钩子拒绝能阻止往窗口投字，不能回滚 Mac 输入法的内部状态。现在没有给 ImmGetVirtualKey 还原原始键。实键的修饰键、按住连发、换输入法、销毁窗口和退出进程时的清理，台子只覆盖了其中一部分。
- 表情和听写与组字共用一个客户。Unicode 编辑框需要按范围改写时保留原文核对。没测实际面板、听写跨选区、RichEdit 和候选框在滚动中的位置。不能保证这些行为没有退步。

#### 给键盘布局那条线

没改 keyboard.rs 和 layout.rs。请在 TranslateMessage 和 ToUnicode 路上让 VK_PROCESSKEY 不出字、不推进死键状态，保留未被输入法接走的原始按键、扫描码、修饰键和连发。特别要合测 Option 死键已交给 NSTextInputContext 时，后一个键不要再被布局拼一次。前端按源类型缓存普通键盘布局，可见 ASCII 没有 Option、没有标记时跳过 handleEvent。Cmd 和 Ctrl 保留原来的处理。

#### 还要有真输入法的 Windows 才能答

ANSI 窗口里这次看到 WM_IME_COMPOSITION 的 wParam 仍是 Unicode，WM_IME_CHAR 和 WM_CHAR 已按代码页转换。请核对这三个消息各自的值。另请记录一次按键同时上字又开始下一串时 VK_PROCESSKEY、原始键和松键的次序，组字中关输入法、撤关联和换焦点时是完成还是取消。没有输入法的 GitHub 机器只问前面无参数的三组题。

#### 请在 Mac 上这样按

1. 用含 0340、0341 的底座运行树，在自绘搜索框选简体拼音，打 nihao，按左右、退格、再补回、空格选「你好」。另试回车选词、Esc 取消、长按退格。检查只上一次，搜索框没有提前提交。
2. 拼到 ni 时依次试点另一扇窗口、关原窗口、换到美式键盘。每次在新位置按 a，不能带来旧拼音。用 Cmd+A、Cmd+C、Cmd+V 和 Ctrl 组合键，试已登记热键。美式布局按 Option+E，再按 E，应只有一个 é。再按 Option+2 看特殊字符。
3. 日文输入 nihon 后空格转换、回车确认。韩文两套式按 gksrmf，检查「한글」和音节交界。用控制键、Command 和空格打开表情面板插入 😀，在普通编辑框和 RichEdit 各试一次选中旧字后听写替换。
4. 窗口挪到两倍屏边缘，换屏、滚动、移动插入符，看候选框跟随且不重复画组字。密码框只按测试字母，不输入真实凭证。游戏里依次试操作、进聊天、退聊天，操作时不应出候选框。

## 底座输入法第二轮

2026-12-27，在 0c5f50e8 上改。[ADR 0337](../adr/0337-base-ime.md)。
只在工作目录里的无窗口台子跑，没有切换输入源、开 Mac 窗口或改系统设置。下面的时间和位置都是台子的数据。

### 题和依据

- 微软「ITextStoreACP::RequestLock」「ITextStoreACPSink::OnLockGranted」。[ime.c](../../tools/nt-answers/ime.c) 的假编辑框在请求里只记接收器、设置定时器并返回 TS_S_ASYNC。回消息泵以后才授权，拒绝锁外写、重复请求和同步请求。只读回调不能拿走队头。先前同步要求被拒后，程序从 IMM 收到字，文本库没写入。
- 微软「ITfThreadMgr::SetFocus」「ITfDocumentMgr::Pop」「ITfContextOwnerCompositionSink」。[ime-stage.py](../../tools/nt-answers/ime-stage.py) 的 `async-doc`、`async-blur`、`async-pop` 在授权前切走再切回文档、切走再切回窗口或弹出上下文。保留旧接收器再回调，三题都要求没有一笔正文写入。另有 `async-rollback` 在已写 ni 后切走，验证再次授权只撤标记。`async-selection` 检查取消恢复原选区，再起一串替换。程序自己收尾看 `async-cancel`、`async-complete`。
- Apple「NSTextInputClient」「NSAttributedString」。台子的 `segments 2 细:東京|粗:へ|细:行く` 用 Foundation 造三段，进同一个标记方法。微软「ImmGetCompositionStringW」「ITfContext::GetProperty」「TrackProperties」「ITfTextEditSink::OnEndEdit」。`stage` 读属性和子句，`async` 在组字回调读显示属性，`async-style` 只在编辑结束通知里取改变的范围和属性。两条 TSF 路都要通过分类管理器、显示属性管理器读回粗细。
- 微软「ITextStoreACP::GetTextExt」「ITextStoreACPSink::OnLayoutChange」。`scroll` 通知后不再打字，`no-layout` 改答 TS_E_NOLAYOUT，`plain` 不建插入符。`vertical` 给横向的插入矩形，`move` 挪窗口，`full` 把无边框窗口铺满虚拟主屏，`cross` 用 `screens 1,2`，按每屏第二版感知移到副屏。
- 微软「EM_SETSEL」「EM_UNDO」。`undo` 在标准 EDIT 选中 abcd 中的 bc，拼音上「你」，连调两次 EM_UNDO。`busy` 在第一个按键让窗口线程睡 2100 毫秒。另有一次连投从 32 格缩到 1 格的标记，再取消两次、另上一个字。按每次替换后的全文和选区核对。实际按键、系统输入源和选词界面在台子入口之前。

### 输出摘录

改前只要求同步，改后先答异步。只读回调后全文长度仍为 0。授权标志、HRESULT 和 UTF-16 都用十六进制。

```text
sync-refused
msg=0102 w=4f60 l=00000001

async=6/00040300
read=80040201/0
grant=6
owner=start/0/0/00000000
store=0,0/006e0069
```

日文的 IMM 一行和 TSF 只读通知。style 斜线后依次是属性、线型、是否粗线。确认时正文没变，没有第二次 store。

```text
msg=010f w=6771 l=000001b8 8=10/7167ac4e78304c884f30 10=5/0202010202 20=16/00000000020000000300000005000000 80=2 100=0
after=1
style=0,2/2/1/0
style=2,1/1/1/1
style=3,2/2/1/0
sel=5,5
owner=end/0/5/00000000
after=1
```

恢复选区、标准 EDIT 的撤销和重做。

```text
store=1,3/0061006200630064
sel=1,3
owner=end/1/2/00000000
owner=start/1/2/00000000
store=1,3/006100680061006f0064
sel=4,4
owner=update/1/3/00000000
store=1,4/0061597d0064

edit=3/00614f600064
undo=1/0061006200630064
undo=1/00614f600064
```

滚动前后是文本库坐标。后面依次摘自退回插入符、左下角、竖排、挪窗、铺满主屏和跨屏。台子输出窗口表单位。副屏起点在虚拟桌面第 1000 个像素，台子按两倍屏统一计数，从 2000 算起。

```text
ext=2,2/217,222
ext=2,2/217,186
ime 109 160 111 178
ime 100 309 101 310
ime 201 238 219 240
ime 249 90 251 108
ime 9 10 11 28
moved=1200,80/320,160/192
ime 2209 90 2211 108
```

### 普通键和连续上字

沿用 [layout_cost](../../base/crates/nt/examples/layout_cost.rs)，本机 release，旧版与新版交换先后各跑 24 次，每次 9 轮，每轮 200 万键。下列是总轮数、中位数和分三组的中位数，单位为纳秒。未见稳定变慢。测量从翻译到取出消息，不含 Mac 事件和窗口绘制。

```text
before 216 12.3465 [12.431999999999999, 12.344000000000001, 12.2905]
layout_cost 216 12.3245 [12.417, 12.3215, 12.263]
```

`speed` 走 64 位普通窗口，用 QueryPerformanceCounter 从第一条 WM_KEYDOWN 到第 500 条 WM_CHAR。每字有一次组字、一次提交，交替「你好」250 次，没有人为间隔。逐字检查，提前关窗时等收齐或超时。前三轮改前，中间三轮改后，末三轮再加上第一键前取位置，先后分批测，有调度波动。三组中位数依次为 857.598、761.730、757.363 毫秒，不据此判断实键变快。

```text
letters=500 total_us=862326
letters=500 total_us=803422
letters=500 total_us=857598
letters=500 total_us=761730
letters=500 total_us=735986
letters=500 total_us=762123
letters=500 total_us=789167
letters=500 total_us=755718
letters=500 total_us=757363
```

### 第一键之前

上轮 B95 实测简体拼音第一次问位置就可能固定横坐标。微软「ITextStoreACPSink::OnLayoutChange」允许文本库在创建视图时报告布局。
`first-layout` 先发 TS_LC_CREATE 再等键。补这一处之前，第一键前只看得到系统插入符。补完以后，文本库在 ready 之前已被问到，第一键后跟着移两格。两次台子输出如下。

```text
ime 109 160 111 178
ime 217 222 219 240

ext=0,0/201,222
lock=6/00000000
ready=1540020 acp=936 focus=1 target=1540020
ime 201 222 203 240
ime 217 222 219 240
```

没在第一键前通知布局、或第一键时锁还没给的程序，仍只能先用已有位置。台子读到的是底座交给输入法的矩形。系统会不会照着挪、竖排时选在哪一边，还得实打。

### 复跑范围

在工作目录内用已有的 Wine 源码和运行时，单编两种位数的 imm32、msctf 和 ime.exe。测试用 MinGW 直接链接，另建测试用的导出表、注册资源和导入库，未跑正式 Wine 打包。把 0343～0349 按顺序用 `patch -p1 -F0` 重放到另一份 0342 后的源码，逐文件比对。
设 `KEAINIE_BASE_HEADLESS=1`，`KEAINIE_HOME` 指向本目录里的新文件夹。给 `tools/nt-answers/ime-stage.py` 依次传底座、测试运行时的 x86_64 ntdll.dll、对应位数的 ime.exe。末尾另加 `second` 只跑第二轮，加 `speed` 单测 500 字。

Rust 检查用 x86_64-apple-darwin，底座格式检查、base-nt 和 base-host 的离线 Clippy（所有目标，警告算错）及输入、队列、台子、DPI 相关单测。全库脚本会查目录外的用户运行时，未跑。沙盒拒绝调度优先级和跨进程放句柄，未重试这两项或提权。nice 打印警告后仍执行了编译。以下是实录。

```text
补丁重放一致
test result: ok. 44 passed; 0 failed; 0 ignored; 0 measured; 964 filtered out; finished in 0.02s
test result: ok. 30 passed; 0 failed; 0 ignored; 0 measured; 738 filtered out; finished in 0.01s
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

两种位数都跑了原来 43 场和新增的 23 场，各 66 场退出码为 0，断言全部通过。

```text
x86_64
通过
first-layout zh-CN 1 1 ime-1e5zk1hu exit 0
async-style ja-JP 1 1 ime-tzqtxgdi exit 0
cross zh-CN 1 4 ime-381z1f9l exit 0
第二轮通过
i686
通过
first-layout zh-CN 1 1 ime-_iik1euj exit 0
async-style ja-JP 1 1 ime-c4756ukt exit 0
cross zh-CN 1 4 ime-5g87eekk exit 0
第二轮通过
```

### 没有答案的地方

这份假编辑框按上述公开接口写。目录里没有 Chromium、Firefox、VS Code 相应实现，没逐家核过调用次序，没跑这些程序或 Office。只测焦点窗口和文本库视图相同、没有另一个编辑会话占用的纯文本。显示属性支持单独取或单独跟踪 `GUID_PROP_ATTRIBUTE`，没做同时跟踪多种属性。标准 EDIT 的 EM_UNDO 不代表自绘框的撤销栈。没跑真 Windows。

给真 Windows 的问题，沿用上面的 ime.c 编法，在已有相应输入法的机器上分别运行，每次在空白窗口出现后 8 秒内输入（假框不画正文，读 stdout），保留完整输出和输入法名称。不要把下面的问题当成已有的答案。

1. `ime.exe async-selection` 打 ni 后按 Esc，选区文字和方向何时恢复？再打 hao 上「好」，替换跨度和最终选区是什么？
2. `ime.exe async-style` 在日语分段转换时移动目标段。正文不变时，OnUpdateComposition、OnEndEdit 的先后次序和各段属性是什么？确认后最后一次通知还有属性吗？
3. `ime.exe async-pop` 和 `ime.exe async-rollback` 分别在授锁前弹栈、在写过标记后失焦。旧接收器还会被要求撤回吗？若先写了标记、再断开文本库，谁负责清原文里的标记？这最后一种还需另出题。底座断开后不再写，不能承诺这种情况下原程序一定清得干净。

### Mac 真机顺序

1. 在标准 EDIT 和自绘框里各选中 abcd 的 bc，打 ni，左右移，按 Esc，检查原文和选区。重打后选「你」，应为 a你d，撤销再重做，各核对一次。长按退格删空组字，再打「好」，看是否多删正文。
2. 每次重新起一串拼音，分别点正文别处、切窗口再回来、按大小写锁定或由本人切英文，检查两处都没有半截拼音。窗口忙两三秒时连打几个词，恢复后核对顺序、重复字和缺字。
3. 在距左边较远处起第一键，拖标题栏、滚动正文、移到不同缩放的屏幕、进出原生全屏。逐次看候选窗和插入符。最后在已有日语输入环境里试竖排和多段转换，看移动目标时只有当前段是粗线。

### 交付状态

`git diff --check` 通过。沙盒在 `git add` 时拒绝创建索引锁，停在这一步，没有暂存或提交。七份补丁是工作目录中的新文件。

```text
fatal: Unable to create '<草稿夹>/ag/cx/b/.git/index.lock': Operation not permitted
```
