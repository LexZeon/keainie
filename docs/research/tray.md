# 托盘图标到菜单栏，2026-12-27

[真 Windows 2025](../../tools/nt-answers/tray/windows-2025.tsv) 给了十行，没有点击记录。
[ADR 0325](../adr/0325-tray-in-menu-bar.md) 说明为什么接在发 WM_COPYDATA 的进程、程序坞和退出怎么算。
这次只跑无窗口，运行时用本目录的 cx-things/rt，宿主用本目录重编的 x86_64 调试版。

## 两种位数和真答案比

改动前 64 位摘录：

```text
Tray/窗口	0 1 1
Tray/加	0 80004005
Tray/版本	0 80004005
```

改后两种位数的完整标准输出相同。去掉回车和 END，只排除「位置」「删后」，分别和真答案用 diff -u 比，都是退出 0。

```text
Tray/窗口	1 1 1
Tray/先改	0 80004005
Tray/加	1 00000000
Tray/再加	0 80004005
Tray/版本	1 00000000
Tray/改	1 00000000
Tray/位置	80004001 0
Tray/删	1 00000000
Tray/再删	0 80004005
Tray/删后	80004001 0
END
```

真机「位置」是 00000000 1，「删后」是 80004005 0。借来的 shell32 在 Shell_NotifyIconGetRect 里直接答
80004001（E_NOTIMPL），没有调到底座。要让程序能问矩形，还要改借来的接口。这次弹菜单用点击位置。

## 无窗口走一遍

[tray-stage.c](../../tools/nt-answers/tray-stage.c) 开隐藏窗口，同一个窗口和号加两个图标，第二个用 GUID。
[tray-stage.py](../../tools/nt-answers/tray-stage.py) 操作台子。编号从 1 起，按登记次序，隐藏的也列。
下面是 64 位的 out 和程序输出摘录。32 位也跑过，窗口号不同，菜单位置和回调相同，两次脚本最后都答 `tray-stage OK`。

```text
> tray
tray 1 hwnd=c0020 id=305397802 v=0 hidden=0 image=1 tip="first"
tray 2 hwnd=c0020 id=305397802 v=0 hidden=1 image=1 tip="second"
.
> trayclick 2 left
隐藏
.
> quit
.
> wait 400
.
> quit
.
> wait 400
.
> trayclick 1 left
click 1 1908 24
.
> tray
tray 1 hwnd=c0020 id=305397802 v=0 hidden=0 image=1 tip="first"
tray 2 hwnd=c0020 id=305397802 v=3 hidden=0 image=1 tip="shown"
.
> trayclick 2 double
click 2 1884 24
.
> tray
tray 1 hwnd=c0020 id=305397802 v=0 hidden=0 image=1 tip="first"
tray 2 hwnd=c0020 id=305397802 v=4 hidden=0 image=1 tip="shown"
.
> trayclick 2 right
click 2 1884 24
.
```

第二个图标改文字、去掉隐藏时也要气泡。标准错误里有这一句：

```text
底座：收到托盘气泡（NIF_INFO），没有打开 Mac 通知
```

a、b 后四个数依次是 wParam 的低高字、lParam 的低高字。3 的双击保留整个号 1234002a。
4 右击的 075c、0018 是 1884、24。前台切换成功。菜单靠右放不下，左移到 1782，右边刚好 1920。点外面没选任何一项。

```text
ready
a 002a 1234 0201 0000
a 002a 1234 0202 0000
shown
b 002a 1234 0201 0000
b 002a 1234 0202 0000
b 002a 1234 0400 0000
b 002a 1234 0203 0000
v4
b 002a 1234 0202 0000
b 002a 1234 0400 0000
b 075c 0018 0204 002a
b 075c 0018 0205 002a
b 075c 0018 007b 002a
popup 1884 24 front=1
closed 0
a 002a 1234 0204 0000
a 002a 1234 0205 0000
```

```text
> windows
window 30022 1782 24 138 28 1 [#32768]
window c0020 0 0 136 39 0 [TrayStage]
.
> click 10 600
.
> tray
tray 1 hwnd=c0020 id=305397802 v=0 hidden=0 image=1 tip="first"
.
> trayclick 1 right
click 1 1908 24
.
```

程序删了第二个，右击第一个直接 ExitProcess，不删第一个。等进程退出后，同一个家、另一个台子开不登记图标的程序：

```text
> tray
.
```

这能查出跨次残留。没测两个进程共用一个台子时的交接，没看过真实菜单栏。台子的 image=1 说明收到位图，颜色、掩码和尺寸另有 Rust 单测。

## 检查和反例

base 里跑 cargo fmt --all --check 和 cargo clippy --offline -j 4 --target 各自的目标 --all-targets -- -D warnings。
fmt 共用源文件，分别设 CARGO_BUILD_TARGET。下面是成功才打的行。

```text
x86_64 fmt OK
aarch64 fmt OK
x86_64 clippy OK
aarch64 clippy OK
```

故意把版本 4 号的位置从 `id << 16` 改成 `id << 15`，x86_64 单测退出 101：

```text
test calls::tray::tests::tray_signed_coordinates ... FAILED
  left: (4294836222, 2300183045)
 right: (4294836222, 305398277)
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 571 filtered out; finished in 0.00s
```

恢复后另有一道位图断言起初把衬边当成全透明。核算插值后邻点 alpha 为 43，白边取一半，预乘结果 0x15151515，改了断言。
最后一轮依次为 x86_64 托盘、台子、退出协调、平常进程锁、windows 的 quit_ 和 aarch64 托盘：

```text
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 569 filtered out; finished in 0.00s
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 566 filtered out; finished in 0.00s
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 568 filtered out; finished in 0.00s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 571 filtered out; finished in 0.39s
test quit_leaves_the_tray_until_its_window_goes ... ok
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 43 filtered out; finished in 15.27s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 517 filtered out; finished in 0.00s
```

沙盒报过以下两句。nice 自己继续执行命令，没能降低优先级。没有另调优先级、打开跨进程传句柄的通道或提权。
没跑全仓检查，脚本会访问目录外的运行时。target-cx 开始 1.1G，最后 1.3G。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

## 在这个克隆重跑

从仓库根目录开始。脚本在给的家里每次另建台子，保留 in、out、log。两种 Windows 位数用同一个 x86_64 宿主和 ntdll 入口。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=4
D="$CARGO_TARGET_DIR/tray"
mkdir -p "$D/tmp"
export TMPDIR="$D/tmp" KEAINIE_BASE_RT="$PWD/cx-things/rt"
export KEAINIE_HOME="$(mktemp -d "$D/home.XXXXXX")" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
B="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base"
N="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
(cd base && nice cargo build --offline -j 4 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
for arch in x86_64 i686; do
    nice "${arch}-w64-mingw32-gcc" -O1 -static tools/nt-answers/tray.c -o "$D/$arch.exe" -lshell32
    nice "${arch}-w64-mingw32-gcc" -O1 -static tools/nt-answers/tray-stage.c -o "$D/test$arch.exe" -lshell32
    nice "$B" --ntdll-start "$N" "$D/$arch.exe"
    nice python3 tools/nt-answers/tray-stage.py "$B" "$N" "$D/test$arch.exe"
done
```

## 留给用户看真菜单栏

本轮已在 target-cx 留下探针。在本克隆根目录，用终端手动运行下面这一段。我没有执行。

```bash
D="$PWD/target-cx/tray"
R="$PWD/cx-things/rt"
env -u KEAINIE_BASE_HEADLESS -u KEAINIE_BASE_STAGE -u KEAINIE_BASE_ONE_DISPLAY \
    KEAINIE_BASE_RT="$R" KEAINIE_HOME="$(mktemp -d "$D/manual.XXXXXX")" \
    nice "$PWD/target-cx/x86_64-apple-darwin/debug/keainie-base" \
    --ntdll-start "$R/lib/wine/x86_64-windows/ntdll.dll" "$D/testx86_64.exe"
```

一分钟内，先看 first 的大小、颜色、提示和程序坞，左点它放出 shown。双击 shown，终端应打 v4。
右击 shown 看菜单是否在按钮下方，点别的程序应收起并删掉 shown。右击 first 退出，看图标消失。
深浅菜单栏各看一次。32 位把最后的文件换成 testi686.exe。

## 问真 Windows

请在有桌面的 Windows 上依次运行这一轮编的 `x86_64.exe 30 0`、`x86_64.exe 30 3`、`x86_64.exe 30 4`。
各做一次左击、一次右击、一次左双击，中间隔两秒。请保留 Tray/通知 的原次序。
3、4 的鼠标松开和 0400、007b 是否都来，谁先到？双击第二次松开还给 0400 吗？
4 的坐标在按下、松开和 007b 时是否一样？当前台子的断言检查的是底座的选择，真机十行没有回答这些问题。
